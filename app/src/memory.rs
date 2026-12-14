//! Audio-safe process-tree memory trimming and Windows QoS/priority protection.
//!
//! Aggressive periodic working-set trims and DevTools stop-the-world GCs while audio plays cause page-fault
//! storms and stalls in Chromium's AudioService and Renderer (WASAPI callbacks, MSE decoding and Web Audio).
//! Meanwhile, Windows 11 Efficiency Mode (EcoQoS) can starve backgrounded audio processes under heavy games.
//!
//! Policy (event-driven, zero periodic wakeups while idle or playing):
//! - Classify every WebView2 child process via `NtQueryInformationProcess(ProcessCommandLineInformation)`:
//!   `AudioService`, `Renderer`, `Gpu`, `NetworkService`, `Browser`, `Other`, plus `Host` (`feathertune.exe`).
//! - **Audio protection:** disable EcoQoS (`PROCESS_POWER_THROTTLING_EXECUTION_SPEED = 0`) and set
//!   `ABOVE_NORMAL_PRIORITY_CLASS` on `AudioService` (never trimmed), and disable EcoQoS on `Renderer` while
//!   playing. When paused in the background, restore default power throttling on `Renderer`.
//! - **Background while playing (tray or minimized):** once after a 3 s settle window, drop lightweight JS/Rust
//!   transient caches (`feathertune.gc()`, `artwork::trim_cache()`) and trim only `Host` and `Gpu` (never
//!   `AudioService`, `Renderer`, `NetworkService` or `Browser`, and never CDP `HeapProfiler.collectGarbage`).
//! - **Background while paused (≥ 15 s, after `AudioContext` suspends):** once, run `feathertune.gc()`,
//!   `HeapProfiler.collectGarbage` and trim the process tree except `AudioService`.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tokio::sync::broadcast::error::RecvError;

use crate::player::Player;

const PLAYING_SETTLE: Duration = Duration::from_secs(3);
/// Wait past Web Audio's 10 s pause-suspend timeout before running a full GC and working-set trim.
const PAUSED_SETTLE: Duration = Duration::from_secs(15);
const GC_SETTLE_DELAY: Duration = Duration::from_millis(400);
/// WebView2 spawns its AudioService lazily on the first playback; re-check shortly after playback begins.
const AUDIO_SPAWN_RECHECK: Duration = Duration::from_secs(2);

const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
const PROCESS_SET_QUOTA: u32 = 0x0100;
const PROCESS_SET_INFORMATION: u32 = 0x0200;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
const INVALID_HANDLE_VALUE: *mut c_void = (-1isize) as *mut c_void;

const PROCESS_POWER_THROTTLING: u32 = 4;
const PROCESS_POWER_THROTTLING_CURRENT_VERSION: u32 = 1;
const PROCESS_POWER_THROTTLING_EXECUTION_SPEED: u32 = 0x1;

/// `ProcessCommandLineInformation` (Windows 8.1+); works with `PROCESS_QUERY_LIMITED_INFORMATION`.
const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
const MAX_CMDLINE_BYTES: usize = 64 * 1024;

static BROWSER_PID: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProcessKind {
    Host,
    Browser,
    AudioService,
    Renderer,
    Gpu,
    NetworkService,
    Other,
}

#[derive(Default)]
struct State {
    background: bool,
    playing: bool,
    generation: u64,
    trimmed_while_playing: bool,
    trimmed_while_paused: bool,
    /// Set whenever `playing` becomes `true` so the worker protects `AudioService`/`Renderer`
    /// (and re-checks once after `AUDIO_SPAWN_RECHECK` for a lazily spawned `AudioService`).
    protect_pending: bool,
    recheck_audio: bool,
    app: Option<AppHandle>,
}

#[derive(Default, Clone)]
struct Summary {
    audio_protected: usize,
    renderer_no_ecoqos: usize,
    gpu_count: usize,
    light_trims: u32,
    full_trims: u32,
}

static WORKER: OnceLock<(Mutex<State>, Condvar)> = OnceLock::new();
static SUMMARY: Mutex<Summary> =
    Mutex::new(Summary { audio_protected: 0, renderer_no_ecoqos: 0, gpu_count: 0, light_trims: 0, full_trims: 0 });

#[repr(C)]
struct ProcessEntry32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: u32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; 260],
}

#[repr(C)]
struct ProcessPowerThrottlingState {
    version: u32,
    control_mask: u32,
    state_mask: u32,
}

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *mut u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut c_void;
    fn CloseHandle(object: *mut c_void) -> i32;
    fn SetProcessWorkingSetSizeEx(process: *mut c_void, min_size: usize, max_size: usize, flags: u32) -> i32;
    fn SetPriorityClass(process: *mut c_void, priority_class: u32) -> i32;
    fn SetProcessInformation(
        process: *mut c_void,
        process_information_class: u32,
        process_information: *const c_void,
        process_information_size: u32,
    ) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> *mut c_void;
    fn Process32FirstW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationProcess(
        process_handle: *mut c_void,
        process_information_class: u32,
        process_information: *mut c_void,
        process_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
}

fn worker() -> &'static (Mutex<State>, Condvar) {
    WORKER.get_or_init(|| {
        let pair = (Mutex::new(State::default()), Condvar::new());
        std::thread::spawn(worker_loop);
        pair
    })
}

/// Starts listening to playback state so audio QoS protection and background memory maintenance follow playback.
pub fn start(app: &AppHandle) {
    {
        let pair = worker();
        let mut state = pair.0.lock().unwrap_or_else(|e| e.into_inner());
        state.app = Some(app.clone());
    }
    let mut rx = app.state::<Player>().subscribe();
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            let playing = match rx.blocking_recv() {
                Ok(event) => !event.state().paused,
                Err(RecvError::Lagged(_)) => app.state::<Player>().current().is_some_and(|s| !s.paused),
                Err(RecvError::Closed) => break,
            };
            set_playing(&app, playing);
        }
    });
}

/// Records the WebView2 browser process ID so process classification and trims cover the full WebView2 tree.
pub fn set_browser_pid(pid: u32) {
    if pid != 0 {
        BROWSER_PID.store(pid, Ordering::Relaxed);
        let pair = worker();
        let mut state = pair.0.lock().unwrap_or_else(|e| e.into_inner());
        state.protect_pending = true;
        pair.1.notify_all();
    }
}

/// Updates whether the main window is in the background (hidden in the tray or minimized on the taskbar).
pub fn set_background(app: &AppHandle, background: bool) {
    let pair = worker();
    let mut state = pair.0.lock().unwrap_or_else(|e| e.into_inner());
    state.app = Some(app.clone());
    if state.background != background {
        state.background = background;
        state.generation = state.generation.wrapping_add(1);
        if background {
            state.protect_pending = true;
        } else {
            state.trimmed_while_playing = false;
            state.trimmed_while_paused = false;
            if state.playing {
                state.protect_pending = true;
            }
        }
        pair.1.notify_all();
    }
}

fn set_playing(app: &AppHandle, playing: bool) {
    let pair = worker();
    let mut state = pair.0.lock().unwrap_or_else(|e| e.into_inner());
    state.app = Some(app.clone());
    if state.playing != playing {
        state.playing = playing;
        state.generation = state.generation.wrapping_add(1);
        if playing {
            state.trimmed_while_paused = false;
            state.protect_pending = true;
            state.recheck_audio = true;
        }
        pair.1.notify_all();
    }
}

/// Diagnostic summary of WebView2 audio protection and background trims.
pub fn status() -> String {
    let s = SUMMARY.lock().unwrap_or_else(|e| e.into_inner()).clone();
    format!(
        "audio_service protected: {}, renderer no-ecoqos: {}, gpu: {}, trims: light={} full={}",
        s.audio_protected, s.renderer_no_ecoqos, s.gpu_count, s.light_trims, s.full_trims
    )
}

fn worker_loop() {
    let pair = worker();
    let mut state = pair.0.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        if state.protect_pending {
            let playing = state.playing;
            let recheck = state.recheck_audio;
            state.protect_pending = false;
            state.recheck_audio = false;
            let generation = state.generation;
            drop(state);

            let audio_count = apply_audio_protection(playing);
            if recheck && playing && audio_count == 0 {
                let guard = pair.0.lock().unwrap_or_else(|e| e.into_inner());
                let (guard, _) = pair
                    .1
                    .wait_timeout_while(guard, AUDIO_SPAWN_RECHECK, |s| {
                        s.generation == generation && !s.protect_pending
                    })
                    .unwrap_or_else(|e| e.into_inner());
                if guard.playing && guard.generation == generation {
                    drop(guard);
                    apply_audio_protection(true);
                    state = pair.0.lock().unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                state = guard;
                continue;
            }
            state = pair.0.lock().unwrap_or_else(|e| e.into_inner());
            continue;
        }

        if !state.background {
            state = pair.1.wait(state).unwrap_or_else(|e| e.into_inner());
            continue;
        }

        let Some(app) = state.app.clone() else {
            state = pair.1.wait(state).unwrap_or_else(|e| e.into_inner());
            continue;
        };

        let generation = state.generation;
        if state.playing {
            if state.trimmed_while_playing {
                state = pair.1.wait(state).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            let (guard, _) = pair
                .1
                .wait_timeout_while(state, PLAYING_SETTLE, |s| {
                    s.background && s.playing && s.generation == generation && !s.protect_pending
                })
                .unwrap_or_else(|e| e.into_inner());
            state = guard;
            if !state.background || !state.playing || state.generation != generation || state.protect_pending {
                continue;
            }
            state.trimmed_while_playing = true;
            drop(state);

            apply_audio_protection(true);
            reclaim_light_caches(&app);
            trim_process_tree(false);

            state = pair.0.lock().unwrap_or_else(|e| e.into_inner());
        } else {
            if state.trimmed_while_paused {
                state = pair.1.wait(state).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            let (guard, _) = pair
                .1
                .wait_timeout_while(state, PAUSED_SETTLE, |s| {
                    s.background && !s.playing && s.generation == generation && !s.protect_pending
                })
                .unwrap_or_else(|e| e.into_inner());
            state = guard;
            if !state.background || state.playing || state.generation != generation || state.protect_pending {
                continue;
            }
            state.trimmed_while_paused = true;
            drop(state);

            // Audio is paused and Web Audio has suspended: safe to release Renderer no-EcoQoS and run one full GC+trim.
            apply_audio_protection(false);
            reclaim_full_caches_and_gc(&app);

            let guard = pair.0.lock().unwrap_or_else(|e| e.into_inner());
            let (guard, _) = pair
                .1
                .wait_timeout_while(guard, GC_SETTLE_DELAY, |s| {
                    s.background && !s.playing && s.generation == generation && !s.protect_pending
                })
                .unwrap_or_else(|e| e.into_inner());
            if !guard.background || guard.playing || guard.generation != generation || guard.protect_pending {
                state = guard;
                continue;
            }
            drop(guard);

            trim_process_tree(true);
            state = pair.0.lock().unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// Drops lightweight caches only (no CDP stop-the-world GC) while audio plays.
fn reclaim_light_caches(app: &AppHandle) {
    crate::artwork::trim_cache();
    if let Some(site) = app.get_webview("site") {
        let _ = site.eval("window.__feathertune?.gc?.()");
    }
}

/// Drops transient caches and triggers a V8/Blink GC while paused in the background.
fn reclaim_full_caches_and_gc(app: &AppHandle) {
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    use windows_core::w;

    reclaim_light_caches(app);
    let Some(site) = app.get_webview("site") else { return };
    let _ = site.with_webview(|wv| unsafe {
        if let Ok(core) = wv.controller().CoreWebView2() {
            let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
            let _ = core.CallDevToolsProtocolMethod(w!("HeapProfiler.collectGarbage"), w!("{}"), &handler);
        }
    });
}

/// Configures Windows EcoQoS and priority for WebView2's `AudioService` and `Renderer` processes.
/// Returns the number of `AudioService` processes found and protected.
fn apply_audio_protection(playing: bool) -> usize {
    let classified = classified_tree();
    let mut audio_protected = 0usize;
    let mut renderer_no_ecoqos = 0usize;
    let mut gpu_count = 0usize;

    for &(pid, kind) in &classified {
        match kind {
            ProcessKind::AudioService => unsafe {
                let handle = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if !handle.is_null() {
                    set_eco_qos(handle, true);
                    let _ = SetPriorityClass(handle, ABOVE_NORMAL_PRIORITY_CLASS);
                    let _ = CloseHandle(handle);
                    audio_protected += 1;
                }
            },
            ProcessKind::Renderer => unsafe {
                let handle = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if !handle.is_null() {
                    set_eco_qos(handle, playing);
                    let _ = CloseHandle(handle);
                    if playing {
                        renderer_no_ecoqos += 1;
                    }
                }
            },
            ProcessKind::Gpu => gpu_count += 1,
            _ => {}
        }
    }

    let mut summary = SUMMARY.lock().unwrap_or_else(|e| e.into_inner());
    let changed = summary.audio_protected != audio_protected || summary.renderer_no_ecoqos != renderer_no_ecoqos;
    summary.audio_protected = audio_protected;
    summary.renderer_no_ecoqos = renderer_no_ecoqos;
    summary.gpu_count = gpu_count;
    drop(summary);

    if changed && (audio_protected > 0 || renderer_no_ecoqos > 0) {
        crate::diag::log(
            "memory",
            format_args!(
                "audio protection: audio_service={audio_protected} (AboveNormal, no-EcoQoS), renderer={renderer_no_ecoqos} (playing={playing}), gpu={gpu_count}"
            ),
        );
    }
    audio_protected
}

/// `disable = true`: opt the process out of Windows 11 Efficiency Mode (EcoQoS).
/// `disable = false`: clear our override and return power throttling control to Windows.
unsafe fn set_eco_qos(handle: *mut c_void, disable: bool) {
    let state = ProcessPowerThrottlingState {
        version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        control_mask: if disable { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
        state_mask: 0,
    };
    unsafe {
        let _ = SetProcessInformation(
            handle,
            PROCESS_POWER_THROTTLING,
            (&state as *const ProcessPowerThrottlingState).cast(),
            size_of::<ProcessPowerThrottlingState>() as u32,
        );
    }
}

/// Trims working sets according to whether playback is paused:
/// - `paused == false`: only `Host` and `Gpu` (never touches `AudioService`, `Renderer`, `NetworkService` or `Browser`).
/// - `paused == true`: full process tree except `AudioService`.
fn trim_process_tree(paused: bool) {
    let classified = classified_tree();
    unsafe {
        for &(pid, kind) in &classified {
            if !should_trim(kind, paused) {
                continue;
            }
            if kind == ProcessKind::Host {
                let _ = SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, 0);
                continue;
            }
            let handle = OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if !handle.is_null() {
                let _ = SetProcessWorkingSetSizeEx(handle, usize::MAX, usize::MAX, 0);
                let _ = CloseHandle(handle);
            }
        }
    }
    let mut summary = SUMMARY.lock().unwrap_or_else(|e| e.into_inner());
    if paused {
        summary.full_trims = summary.full_trims.saturating_add(1);
    } else {
        summary.light_trims = summary.light_trims.saturating_add(1);
    }
}

fn should_trim(kind: ProcessKind, paused: bool) -> bool {
    match kind {
        ProcessKind::AudioService => false,
        ProcessKind::Host | ProcessKind::Gpu => true,
        ProcessKind::Browser | ProcessKind::Renderer | ProcessKind::NetworkService | ProcessKind::Other => paused,
    }
}

fn classified_tree() -> Vec<(u32, ProcessKind)> {
    let self_pid = std::process::id();
    let browser_pid = BROWSER_PID.load(Ordering::Relaxed);
    let mut roots = Vec::with_capacity(2);
    roots.push(self_pid);
    if browser_pid != 0 && browser_pid != self_pid {
        roots.push(browser_pid);
    }
    let snapshot = snapshot_processes();
    let pids = collect_descendants(&roots, &snapshot);
    pids.into_iter()
        .filter(|&pid| pid != 0)
        .map(|pid| {
            let kind = if pid == self_pid {
                ProcessKind::Host
            } else if pid == browser_pid {
                ProcessKind::Browser
            } else {
                let cmd = process_command_line(pid).unwrap_or_default();
                classify_command_line(&cmd, false, false)
            };
            (pid, kind)
        })
        .collect()
}

fn classify_command_line(cmd: &str, is_self: bool, is_browser: bool) -> ProcessKind {
    if is_self {
        return ProcessKind::Host;
    }
    if is_browser {
        return ProcessKind::Browser;
    }
    let lower = cmd.to_ascii_lowercase();
    if lower.contains("audio.mojom.audioservice") {
        ProcessKind::AudioService
    } else if lower.contains("network.mojom.networkservice") {
        ProcessKind::NetworkService
    } else if lower.contains("--type=renderer") {
        ProcessKind::Renderer
    } else if lower.contains("--type=gpu-process") {
        ProcessKind::Gpu
    } else if !lower.contains("--type=") && !lower.is_empty() {
        ProcessKind::Browser
    } else {
        ProcessKind::Other
    }
}

fn process_command_line(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut size = 1024usize;
        let mut buf = vec![0u8; size];
        let mut needed = 0u32;
        let mut status = NtQueryInformationProcess(
            handle,
            PROCESS_COMMAND_LINE_INFORMATION,
            buf.as_mut_ptr().cast(),
            size as u32,
            &mut needed,
        );
        if status < 0 && (needed as usize) > size && (needed as usize) <= MAX_CMDLINE_BYTES {
            size = needed as usize;
            buf.resize(size, 0);
            status = NtQueryInformationProcess(
                handle,
                PROCESS_COMMAND_LINE_INFORMATION,
                buf.as_mut_ptr().cast(),
                size as u32,
                &mut needed,
            );
        }
        let _ = CloseHandle(handle);
        if status < 0 || buf.len() < size_of::<UnicodeString>() {
            return None;
        }
        let us = &*(buf.as_ptr().cast::<UnicodeString>());
        if us.buffer.is_null() || us.length == 0 {
            return None;
        }
        let base = buf.as_ptr() as usize;
        let ptr = us.buffer as usize;
        let byte_len = usize::from(us.length);
        if ptr < base || ptr.checked_add(byte_len).is_none_or(|end| end > base + buf.len()) {
            return None;
        }
        let units = std::slice::from_raw_parts(us.buffer, byte_len / 2);
        Some(String::from_utf16_lossy(units))
    }
}

fn snapshot_processes() -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry = ProcessEntry32W {
            dw_size: size_of::<ProcessEntry32W>() as u32,
            cnt_usage: 0,
            th32_process_id: 0,
            th32_default_heap_id: 0,
            th32_module_id: 0,
            cnt_threads: 0,
            th32_parent_process_id: 0,
            pc_pri_class_base: 0,
            dw_flags: 0,
            sz_exe_file: [0; 260],
        };
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                out.push((entry.th32_process_id, entry.th32_parent_process_id));
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Returns all unique PIDs in `roots` plus every transitive descendant found in `entries` (`(pid, ppid)`).
fn collect_descendants(roots: &[u32], entries: &[(u32, u32)]) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for &(pid, ppid) in entries {
        if pid != 0 && pid != ppid {
            children.entry(ppid).or_default().push(pid);
        }
    }
    let mut visited = HashSet::new();
    let mut stack: Vec<u32> = Vec::new();
    for &root in roots {
        if root != 0 && visited.insert(root) {
            stack.push(root);
        }
    }
    let mut result = Vec::new();
    while let Some(pid) = stack.pop() {
        result.push(pid);
        if let Some(kids) = children.get(&pid) {
            for &kid in kids {
                if visited.insert(kid) {
                    stack.push(kid);
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_full_process_tree_without_cycles() {
        let entries = [
            (100, 1),
            (200, 100),
            (201, 200),
            (202, 200),
            (300, 1),
            (301, 300),
            (999, 1),
            // Self-parenting and cycle edge cases must terminate cleanly.
            (400, 400),
            (203, 201),
            (201, 203),
        ];
        let mut got = collect_descendants(&[100, 300], &entries);
        got.sort_unstable();
        assert_eq!(got, vec![100, 200, 201, 202, 203, 300, 301]);
    }

    #[test]
    fn classifies_webview2_process_command_lines() {
        assert_eq!(classify_command_line("anything", true, false), ProcessKind::Host);
        assert_eq!(classify_command_line("anything", false, true), ProcessKind::Browser);
        assert_eq!(
            classify_command_line(
                r#""msedgewebview2.exe" --type=utility --utility-sub-type=audio.mojom.AudioService --lang=en-US"#,
                false,
                false
            ),
            ProcessKind::AudioService
        );
        assert_eq!(
            classify_command_line(
                r#""msedgewebview2.exe" --type=utility --utility-sub-type=network.mojom.NetworkService"#,
                false,
                false
            ),
            ProcessKind::NetworkService
        );
        assert_eq!(
            classify_command_line(r#""msedgewebview2.exe" --type=renderer --renderer-client-id=4"#, false, false),
            ProcessKind::Renderer
        );
        assert_eq!(
            classify_command_line(r#""msedgewebview2.exe" --type=gpu-process --gpu-preferences=..."#, false, false),
            ProcessKind::Gpu
        );
        assert_eq!(
            classify_command_line(
                r#""msedgewebview2.exe" --type=utility --utility-sub-type=storage.mojom.StorageService"#,
                false,
                false
            ),
            ProcessKind::Other
        );
        assert_eq!(
            classify_command_line(r#""msedgewebview2.exe" --embedded-browser-webview=1"#, false, false),
            ProcessKind::Browser
        );
    }

    #[test]
    fn never_trims_audio_or_active_playback_processes() {
        // While playing: only Host and idle GPU may be trimmed.
        assert!(!should_trim(ProcessKind::AudioService, false));
        assert!(!should_trim(ProcessKind::Renderer, false));
        assert!(!should_trim(ProcessKind::NetworkService, false));
        assert!(!should_trim(ProcessKind::Browser, false));
        assert!(!should_trim(ProcessKind::Other, false));
        assert!(should_trim(ProcessKind::Host, false));
        assert!(should_trim(ProcessKind::Gpu, false));

        // While paused: everything except AudioService may be trimmed.
        assert!(!should_trim(ProcessKind::AudioService, true));
        assert!(should_trim(ProcessKind::Renderer, true));
        assert!(should_trim(ProcessKind::NetworkService, true));
        assert!(should_trim(ProcessKind::Browser, true));
        assert!(should_trim(ProcessKind::Other, true));
        assert!(should_trim(ProcessKind::Host, true));
        assert!(should_trim(ProcessKind::Gpu, true));
    }
}
