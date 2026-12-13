//! Process-tree memory trimming and tray leak prevention.
//!
//! When the main window hides to the tray, WebView2's `MemoryUsageTargetLevel::Low` alone lets
//! V8 heaps, Blink caches, and working-set pages climb over long playback sessions. One lazy
//! background thread (parked indefinitely while the window is visible — zero wakeups) waits a
//! short settle window after hiding, asks the page to drop transient caches, triggers a V8/Blink
//! GC through WebView2's DevTools protocol (`HeapProfiler.collectGarbage`), drops Rust's cached
//! artwork data URL, and trims the working set of this process plus the WebView2 process tree.
//! While the window remains hidden it repeats gently every two minutes so long tray sessions stay
//! flat in both private bytes and working set.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use tauri::{AppHandle, Manager};

const INITIAL_DELAY: Duration = Duration::from_millis(2500);
const GC_SETTLE_DELAY: Duration = Duration::from_millis(400);
const TRAY_INTERVAL: Duration = Duration::from_secs(120);

const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
const PROCESS_SET_QUOTA: u32 = 0x0100;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const INVALID_HANDLE_VALUE: *mut c_void = (-1isize) as *mut c_void;

static BROWSER_PID: AtomicU32 = AtomicU32::new(0);

#[derive(Default)]
struct State {
    hidden: bool,
    generation: u64,
    app: Option<AppHandle>,
}

static WORKER: OnceLock<(Mutex<State>, Condvar)> = OnceLock::new();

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

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut c_void;
    fn CloseHandle(object: *mut c_void) -> i32;
    fn SetProcessWorkingSetSizeEx(process: *mut c_void, min_size: usize, max_size: usize, flags: u32) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> *mut c_void;
    fn Process32FirstW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
}

/// Records the WebView2 browser process ID so tray trims cover the full WebView2 process tree.
pub fn set_browser_pid(pid: u32) {
    if pid != 0 {
        BROWSER_PID.store(pid, Ordering::Relaxed);
    }
}

/// Starts or stops the tray maintenance loop when the main window hides or returns.
pub fn set_hidden(app: &AppHandle, hidden: bool) {
    let pair = WORKER.get_or_init(|| {
        let pair = (Mutex::new(State::default()), Condvar::new());
        std::thread::spawn(worker_loop);
        pair
    });
    let mut state = pair.0.lock().unwrap();
    state.app = Some(app.clone());
    if state.hidden != hidden {
        state.hidden = hidden;
        state.generation = state.generation.wrapping_add(1);
        pair.1.notify_all();
    }
}

fn worker_loop() {
    let pair = WORKER.get().expect("initialized before spawn");
    let mut state = pair.0.lock().unwrap();
    loop {
        while !state.hidden {
            state = pair.1.wait(state).unwrap();
        }
        let generation = state.generation;
        let Some(app) = state.app.clone() else {
            state = pair.1.wait(state).unwrap();
            continue;
        };

        let (guard, _) =
            pair.1.wait_timeout_while(state, INITIAL_DELAY, |s| s.hidden && s.generation == generation).unwrap();
        state = guard;

        while state.hidden && state.generation == generation {
            drop(state);
            reclaim_caches_and_gc(&app);

            let guard = pair.0.lock().unwrap();
            let (guard, _) =
                pair.1.wait_timeout_while(guard, GC_SETTLE_DELAY, |s| s.hidden && s.generation == generation).unwrap();
            if !guard.hidden || guard.generation != generation {
                state = guard;
                break;
            }
            drop(guard);

            trim_process_tree();

            let guard = pair.0.lock().unwrap();
            let (guard, _) =
                pair.1.wait_timeout_while(guard, TRAY_INTERVAL, |s| s.hidden && s.generation == generation).unwrap();
            state = guard;
        }
    }
}

fn reclaim_caches_and_gc(app: &AppHandle) {
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    use windows_core::w;

    crate::artwork::trim_cache();
    let Some(site) = app.get_webview("site") else { return };
    let _ = site.eval("window.__feathertune?.gc?.()");
    let _ = site.with_webview(|wv| unsafe {
        if let Ok(core) = wv.controller().CoreWebView2() {
            let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
            let _ = core.CallDevToolsProtocolMethod(w!("HeapProfiler.collectGarbage"), w!("{}"), &handler);
        }
    });
}

/// Trims the working set of this process and every descendant of this process and WebView2's browser process.
pub fn trim_process_tree() {
    let self_pid = std::process::id();
    let browser_pid = BROWSER_PID.load(Ordering::Relaxed);
    let mut roots = Vec::with_capacity(2);
    roots.push(self_pid);
    if browser_pid != 0 && browser_pid != self_pid {
        roots.push(browser_pid);
    }

    let snapshot = snapshot_processes();
    let targets = collect_descendants(&roots, &snapshot);

    unsafe {
        // Trim our own process via the pseudo-handle directly.
        let _ = SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, 0);
        for pid in targets {
            if pid == self_pid || pid == 0 {
                continue;
            }
            let handle = OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if !handle.is_null() {
                let _ = SetProcessWorkingSetSizeEx(handle, usize::MAX, usize::MAX, 0);
                let _ = CloseHandle(handle);
            }
        }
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
}
