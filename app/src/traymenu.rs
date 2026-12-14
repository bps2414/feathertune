//! The tray menu in the app's look (plugin `themed_tray_menu`): a native popup drawn with Direct2D
//! like the mini player (the album ink and glows, or the system colors), with the track and
//! previous / play-pause / next on top and the tray items below. Without the plugin the tray keeps the
//! Windows menu (main.rs).
//!
//! - Opened by a right click on the tray icon, at the cursor, inside the work area of its monitor;
//!   sized for that monitor's DPI. Its items and their states are read when it opens.
//! - It closes when it loses the focus, on Esc, on a click outside or after an item runs. If Windows
//!   does not give it the foreground, it captures the mouse so a click outside still closes it; as
//!   the capture is dropped silently when another window is activated (a click on another app, the
//!   Start menu, Alt+Tab), it also closes when it loses the capture, when the app is deactivated and,
//!   on a 250 ms timer that exists only while it is open that way, when the foreground window changes.
//! - Keyboard: Up/Down move between the items, Enter or Space runs one.
//! - It exists only while open, and repaints only on hover and focus changes (no timer). Screen
//!   readers do not see it as a menu, unlike the Windows one: turn the plugin off for that.

use std::cell::RefCell;
use std::sync::Once;
use std::sync::atomic::{AtomicIsize, Ordering};

use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, IDWriteTextFormat,
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    GWLP_USERDATA, GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, IDC_ARROW, KillTimer,
    LoadCursorW, RegisterClassExW, SW_SHOW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, ShowWindow, WA_INACTIVE,
    WM_ACTIVATE, WM_ACTIVATEAPP, WM_CAPTURECHANGED, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_TIMER, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{Result, w};

use crate::gfx::{self, ICON_FONT, TEXT_FONT, WM_MOUSELEAVE, point, rect};
use crate::i18n::t;
use crate::player::Player;
use crate::settings::Live;

/// Sizes in DIPs.
const WIDTH: f32 = 272.0;
const PAD: f32 = 6.0;
const HEADER: f32 = 62.0;
const ITEM: f32 = 32.0;
const SEPARATOR: f32 = 9.0;
const CONTROL: f32 = 34.0;
/// The static glows behind the header: center, radii and strength (like the mini player's).
const GLOWS: [(f32, f32, f32, f32, f32); 2] = [(WIDTH, 0.0, 200.0, 110.0, 0.5), (40.0, 0.0, 160.0, 80.0, 0.35)];

/// Watches the foreground window while the menu holds the mouse capture instead of the foreground.
const WATCH_TIMER: usize = 0xfeb3;
const WATCH_MS: u32 = 250;

/// The open menu, 0 when closed. Main thread only.
static WINDOW: AtomicIsize = AtomicIsize::new(0);

enum Entry {
    Item { id: &'static str, label: String, checked: Option<bool>, enabled: bool },
    Separator,
}

#[derive(Clone, Copy, PartialEq)]
enum Target {
    /// previous, play/pause, next
    Control(usize),
    Item(usize),
}

const CONTROLS: [&str; 3] = ["previous", "play_pause", "next"];

struct Menu {
    app: AppHandle,
    entries: Vec<Entry>,
    title: String,
    artist: String,
    playing: bool,
    has_track: bool,
    surface: gfx::Surface,
    glows: gfx::GlowSets,
    name: IDWriteTextFormat,
    small: IDWriteTextFormat,
    label: IDWriteTextFormat,
    icons: IDWriteTextFormat,
    hover: Option<Target>,
    pressed: Option<Target>,
    /// Item focused with the keyboard.
    focus: Option<usize>,
    tracking: bool,
    /// The mouse is captured (no foreground): a click outside closes it.
    captured: bool,
    /// The foreground window when it opened that way: it closes when another one takes over.
    foreground: isize,
    /// DestroyWindow was called (it sends WM_ACTIVATE on the way).
    closing: bool,
}

pub fn is_open() -> bool {
    WINDOW.load(Ordering::Relaxed) != 0
}

/// Opens the menu at the cursor (any thread).
pub fn open(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let open = WINDOW.load(Ordering::Relaxed);
        if open != 0 {
            let _ = unsafe { DestroyWindow(HWND(open as _)) };
        }
        if let Err(e) = unsafe { create(&handle) } {
            eprintln!("tray menu unavailable: {e}");
        } else {
            crate::album_color::wake();
        }
    });
}

/// The items and their states, now.
fn entries(app: &AppHandle) -> Vec<Entry> {
    let item = |id, label: &'static str, checked, enabled| Entry::Item { id, label: t(label).into(), checked, enabled };
    let shown = app.get_window("main").is_some_and(|w| w.is_visible().unwrap_or(false));
    let live = app.state::<Live>();
    let lyrics = live.plugin("desktop_lyrics");
    let lyrics_open = crate::desktop_lyrics::is_open();
    let lastfm = app.try_state::<crate::lastfm::LastFm>().map(|l| l.connected());
    let mut list = vec![
        item("toggle", if shown { "Hide window" } else { "Show window" }, None, true),
        item("mini_player", "Mini player", Some(crate::miniplayer::is_open()), live.plugin("mini_player")),
        item("desktop_lyrics", "Floating lyrics", Some(lyrics_open), lyrics),
    ];
    if lyrics_open {
        let label = if crate::desktop_lyrics::is_locked() { "Unlock floating lyrics" } else { "Lock floating lyrics" };
        list.push(item("desktop_lyrics_lock", label, None, true));
    }
    list.push(item("share_lyrics", "Share lyrics...", None, live.plugin("share_lyrics")));
    list.push(item("share_song", "Share song...", None, live.plugin("share_lyrics")));
    if crate::stage::available() {
        list.push(item("stage", "Stage", None, !crate::game_mode::is_on()));
    }
    list.push(item("reload", "Reload page", None, true));
    // The sleep timer: a flat group, the one set now checked (with the minutes left).
    if live.plugin("sleep_timer") {
        let usable = crate::sleep_timer::available(app);
        list.push(Entry::Separator);
        let ids =
            std::iter::once(crate::sleep_timer::OFF_ID).chain(crate::sleep_timer::ITEMS.iter().map(|&(id, _)| id));
        for id in ids {
            let checked = crate::sleep_timer::checked(id);
            let label = crate::sleep_timer::label(id, true);
            list.push(Entry::Item { id, label, checked: Some(checked), enabled: usable });
        }
    }
    list.extend([
        Entry::Separator,
        item("autostart", "Start with Windows", Some(app.autolaunch().is_enabled().unwrap_or(false)), true),
        item("lastfm", crate::lastfm_label(lastfm), None, lastfm.is_some()),
        item("settings", "Settings", None, true),
    ]);
    if crate::profiles::several() {
        list.push(item("switch_profile", "Switch profile...", None, true));
    }
    list.extend([Entry::Separator, item("quit", "Quit", None, true)]);
    list
}

fn height(entries: &[Entry]) -> f32 {
    HEADER
        + SEPARATOR
        + entries.iter().map(|e| if matches!(e, Entry::Separator) { SEPARATOR } else { ITEM }).sum::<f32>()
        + PAD
}

fn control_rect(i: usize) -> D2D_RECT_F {
    let right = WIDTH - 10.0 - (2 - i) as f32 * (CONTROL + 2.0);
    rect(right - CONTROL, 14.0, right, 14.0 + CONTROL)
}

/// The band of every entry, in order.
fn entry_rects(entries: &[Entry]) -> Vec<D2D_RECT_F> {
    let mut y = HEADER + SEPARATOR;
    entries
        .iter()
        .map(|e| {
            let h = if matches!(e, Entry::Separator) { SEPARATOR } else { ITEM };
            y += h;
            rect(PAD, y - h, WIDTH - PAD, y)
        })
        .collect()
}

impl Menu {
    fn hit(&self, x: f32, y: f32) -> Option<Target> {
        let inside = |r: D2D_RECT_F| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y);
        if let Some(i) = (0..3).find(|i| inside(control_rect(*i))) {
            return self.has_track.then_some(Target::Control(i));
        }
        let rects = entry_rects(&self.entries);
        (0..rects.len())
            .find(|i| matches!(self.entries[*i], Entry::Item { enabled: true, .. }) && inside(rects[*i]))
            .map(Target::Item)
    }

    /// The next enabled item from `from` in `step` (±1), wrapping.
    fn step_focus(&self, step: isize) -> Option<usize> {
        let n = self.entries.len() as isize;
        let start = self.focus.map_or(if step > 0 { -1 } else { n }, |f| f as isize);
        (1..=n)
            .map(|k| (start + step * k).rem_euclid(n) as usize)
            .find(|i| matches!(self.entries[*i], Entry::Item { enabled: true, .. }))
    }

    fn paint(&mut self, hwnd: HWND) {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut client);
        }
        let pal = gfx::palette();
        let theme = gfx::blend().to;
        let total = height(&self.entries);
        let rects = entry_rects(&self.entries);
        let glows = &mut self.glows;
        let (hover, pressed, focus) = (self.hover, self.pressed, self.focus);
        let (entries, title, artist) = (&self.entries, &self.title, &self.artist);
        let (name, small, label, icons) = (&self.name, &self.small, &self.label, &self.icons);
        let (has_track, playing) = (self.has_track, self.playing);
        self.surface.paint(hwnd, client, |c| {
            c.fill(rect(0.0, 0.0, WIDTH, total), pal.background);
            if let Some(theme) = theme {
                glows.prepare(c, &[theme]);
                for (brush, (x, y, rx, ry, alpha)) in glows.get(&theme).unwrap_or_default().iter().zip(GLOWS) {
                    unsafe {
                        brush.SetCenter(point(x, y));
                        brush.SetRadiusX(rx);
                        brush.SetRadiusY(ry);
                        brush.SetOpacity(alpha);
                    }
                    c.fill_with(rect(0.0, 0.0, WIDTH, HEADER), brush);
                }
            }
            let text_right = control_rect(0).left - 8.0;
            if has_track {
                c.text(title, name, rect(14.0, 12.0, text_right, 32.0), pal.text);
                c.text(artist, small, rect(14.0, 32.0, text_right, 50.0), gfx::with_alpha(pal.text, 0.7));
            } else {
                c.text(t("Nothing playing"), name, rect(14.0, 12.0, text_right, 50.0), gfx::with_alpha(pal.text, 0.7));
            }
            for (i, glyph) in ["\u{e892}", if playing { "\u{e769}" } else { "\u{e768}" }, "\u{e893}"].iter().enumerate()
            {
                let r = control_rect(i);
                let t = Target::Control(i);
                let mut color = gfx::with_alpha(pal.text, if has_track { 1.0 } else { 0.35 });
                if i == 1 {
                    // Play/pause is a solid disc with the glyph cut in the background color, as in the mini player.
                    let alpha = if pressed == Some(t) {
                        0.75
                    } else if hover == Some(t) {
                        1.0
                    } else {
                        0.9
                    };
                    c.pill(r, CONTROL / 2.0, gfx::with_alpha(pal.text, alpha * if has_track { 1.0 } else { 0.35 }));
                    color = pal.background;
                } else if hover == Some(t) || pressed == Some(t) {
                    c.pill(r, 8.0, gfx::with_alpha(pal.text, if pressed == Some(t) { 0.1 } else { 0.16 }));
                }
                c.text(glyph, icons, r, color);
            }
            c.fill(rect(PAD + 8.0, HEADER + 4.0, WIDTH - PAD - 8.0, HEADER + 5.0), gfx::with_alpha(pal.text, 0.1));
            for (i, (entry, r)) in entries.iter().zip(&rects).enumerate() {
                match entry {
                    Entry::Separator => {
                        let mid = (r.top + r.bottom) / 2.0;
                        c.fill(rect(r.left + 8.0, mid, r.right - 8.0, mid + 1.0), gfx::with_alpha(pal.text, 0.1));
                    }
                    Entry::Item { label: text, checked, enabled, .. } => {
                        let t = Target::Item(i);
                        if *enabled && (hover == Some(t) || pressed == Some(t) || focus == Some(i)) {
                            c.pill(*r, 6.0, gfx::with_alpha(pal.text, if pressed == Some(t) { 0.08 } else { 0.12 }));
                        }
                        let color = gfx::with_alpha(pal.text, if *enabled { 1.0 } else { 0.4 });
                        if *checked == Some(true) {
                            c.text("\u{e73e}", icons, rect(r.left, r.top, r.left + 30.0, r.bottom), color);
                        }
                        c.text(text, label, rect(r.left + 32.0, r.top, r.right - 10.0, r.bottom), color);
                    }
                }
            }
        });
    }

    /// Marks closing and returns whether `DestroyWindow` should run after dropping the borrow.
    fn begin_close(&mut self) -> bool {
        !std::mem::replace(&mut self.closing, true)
    }

    /// Resolves a control or an item to run after closing the menu.
    fn pick(&mut self, target: Target) -> Option<(AppHandle, &'static str)> {
        let id = match target {
            Target::Control(i) => CONTROLS[i],
            Target::Item(i) => match self.entries[i] {
                Entry::Item { id, enabled: true, .. } => id,
                _ => return None,
            },
        };
        Some((self.app.clone(), id))
    }

    fn set_hover(&mut self, hwnd: HWND, hover: Option<Target>) {
        if !self.tracking {
            self.tracking = gfx::track_mouse_leave(hwnd, false);
        }
        if self.hover != hover {
            self.hover = hover;
            if hover.is_some() {
                self.focus = None;
            }
            gfx::invalidate(hwnd);
        }
    }
}

type Cell = RefCell<Menu>;

fn with_menu<R>(hwnd: HWND, f: impl FnOnce(&mut Menu) -> R) -> Option<R> {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Cell;
    if ptr.is_null() {
        return None;
    }
    let mut guard = unsafe { &*ptr }.try_borrow_mut().ok()?;
    Some(f(&mut guard))
}

unsafe fn create(app: &AppHandle) -> Result<()> {
    static REGISTER: Once = Once::new();
    let instance = unsafe { GetModuleHandleW(None)? };
    let class = w!("feathertune-tray-menu");
    REGISTER.call_once(|| unsafe {
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
    });
    let state = app.state::<Player>().current();
    let font = |family: &str, size, weight, align| gfx::text_format(family, size, weight, align);
    let menu = Menu {
        app: app.clone(),
        entries: entries(app),
        title: state.as_ref().map(|s| s.track.title.clone()).unwrap_or_default(),
        artist: state.as_ref().map(|s| s.track.artist.clone()).unwrap_or_default(),
        playing: state.as_ref().is_some_and(|s| !s.paused),
        has_track: state.is_some(),
        surface: gfx::Surface::default(),
        glows: gfx::GlowSets::default(),
        name: font(TEXT_FONT, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING)?,
        small: font(TEXT_FONT, 12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING)?,
        label: font(TEXT_FONT, 13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING)?,
        icons: font(ICON_FONT, 13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER)?,
        hover: None,
        pressed: None,
        focus: None,
        tracking: false,
        captured: false,
        foreground: 0,
        closing: false,
    };
    let total = height(&menu.entries);
    let mut cursor = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut cursor);
    }
    let mut slot = Some(Box::new(RefCell::new(menu)));
    // On success WM_NCCREATE takes the box (freed in WM_NCDESTROY).
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class,
            w!("feathertune menu"),
            WS_POPUP,
            cursor.x,
            cursor.y,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            Some((&raw mut slot).cast()),
        )?
    };
    WINDOW.store(hwnd.0 as isize, Ordering::Relaxed);
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    // Opens away from the edge the tray is on, inside the target monitor's work area at its DPI.
    gfx::place_in_work_area(hwnd, info.rcWork, WIDTH, total, |w, h, _| {
        let x = if cursor.x + w > info.rcWork.right { cursor.x - w } else { cursor.x };
        let y = if cursor.y + h > info.rcWork.bottom { cursor.y - h } else { cursor.y };
        (x, y)
    });
    gfx::round_corners(hwnd);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = BringWindowToTop(hwnd);
        if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0 && !SetForegroundWindow(hwnd).as_bool() {
            SetCapture(hwnd);
            let fg = GetForegroundWindow().0 as isize;
            with_menu(hwnd, |m| {
                m.captured = true;
                m.foreground = fg;
            });
            SetTimer(Some(hwnd), WATCH_TIMER, WATCH_MS, None);
        }
    }
    Ok(())
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let create = &*(lparam.0 as *const CREATESTRUCTW);
            let slot = &mut *create.lpCreateParams.cast::<Option<Box<Cell>>>();
            if let Some(boxed) = slot.take() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(boxed) as isize);
            }
        }
        let close_now = || {
            if with_menu(hwnd, Menu::begin_close) == Some(true) {
                let _ = DestroyWindow(hwnd);
            }
        };
        let run_target = |target: Target| {
            if let Some((app, id)) = with_menu(hwnd, |m| m.pick(target)).flatten() {
                close_now();
                crate::tray_command(&app, id);
            }
        };
        match msg {
            WM_ACTIVATE if (wparam.0 & 0xffff) as u32 == WA_INACTIVE => {
                close_now();
                return LRESULT(0);
            }
            WM_ACTIVATEAPP if wparam.0 == 0 => {
                close_now();
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                if with_menu(hwnd, |m| m.captured) == Some(true) {
                    close_now();
                    return LRESULT(0);
                }
            }
            WM_TIMER if wparam.0 == WATCH_TIMER => {
                let now = GetForegroundWindow().0 as isize;
                if with_menu(hwnd, |m| now != m.foreground && now != hwnd.0 as isize) == Some(true) {
                    close_now();
                }
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let (x, y) = gfx::client_dip(hwnd, lparam);
                with_menu(hwnd, |m| {
                    let hover = m.hit(x, y);
                    m.set_hover(hwnd, hover);
                });
            }
            WM_MOUSELEAVE => {
                with_menu(hwnd, |m| {
                    m.tracking = false;
                    if m.hover.take().is_some() | m.pressed.take().is_some() {
                        gfx::invalidate(hwnd);
                    }
                });
            }
            WM_LBUTTONDOWN => {
                let (x, y) = gfx::client_dip(hwnd, lparam);
                let close = with_menu(hwnd, |m| {
                    if m.captured && (x < 0.0 || y < 0.0 || x >= WIDTH || y >= height(&m.entries)) {
                        return true;
                    }
                    m.pressed = m.hit(x, y);
                    gfx::invalidate(hwnd);
                    false
                });
                if close == Some(true) {
                    close_now();
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let (x, y) = gfx::client_dip(hwnd, lparam);
                let clicked = with_menu(hwnd, |m| {
                    let clicked = m.hit(x, y).filter(|t| m.pressed == Some(*t));
                    m.pressed = None;
                    gfx::invalidate(hwnd);
                    clicked
                })
                .flatten();
                if let Some(t) = clicked {
                    run_target(t);
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                enum KeyAction {
                    None,
                    Close,
                    Activate(Target),
                }
                let key = wparam.0 as u16;
                let action = with_menu(hwnd, |m| {
                    if key == VK_ESCAPE.0 {
                        KeyAction::Close
                    } else if key == VK_DOWN.0 || key == VK_UP.0 {
                        m.focus = m.step_focus(if key == VK_DOWN.0 { 1 } else { -1 });
                        m.hover = None;
                        gfx::invalidate(hwnd);
                        KeyAction::None
                    } else if (key == VK_RETURN.0 || key == VK_SPACE.0)
                        && let Some(i) = m.focus
                    {
                        KeyAction::Activate(Target::Item(i))
                    } else {
                        KeyAction::None
                    }
                });
                match action {
                    Some(KeyAction::Close) => close_now(),
                    Some(KeyAction::Activate(t)) => run_target(t),
                    _ => {}
                }
                return LRESULT(0);
            }
            WM_PAINT => {
                with_menu(hwnd, |m| m.paint(hwnd));
                return LRESULT(0);
            }
            WM_DESTROY => {
                let _ = KillTimer(Some(hwnd), WATCH_TIMER);
                let captured = with_menu(hwnd, |m| {
                    m.closing = true;
                    m.captured
                }) == Some(true);
                if captured {
                    let _ = ReleaseCapture();
                }
                WINDOW.store(0, Ordering::Relaxed);
            }
            WM_NCDESTROY => {
                let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut Cell;
                if !ptr.is_null() {
                    drop(Box::from_raw(ptr));
                }
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}
