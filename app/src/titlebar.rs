//! Native title bar of the main window. The window has no system frame (`decorations(false)`; tao
//! keeps `WS_CAPTION`/`WS_SIZEBOX`, so snap, the min/max animations and the side and bottom resize
//! borders stay native). This module subclasses the window and draws a strip at the top of the
//! client area with Direct2D/DirectWrite (gfx.rs); the site is a child webview placed below it.
//! Nothing here is HTML, so the page gets no new permission.
//!
//! - WM_NCHITTEST: the top resize border comes from tao; on the strip the caption buttons answer
//!   HTMINBUTTON/HTMAXBUTTON/HTCLOSE (HTMAXBUTTON is what shows the Windows 11 snap layouts), the
//!   share lyrics, stage (stage.rs; dimmed in game mode), game mode, mini player and settings buttons are client
//!   area and the rest is HTCAPTION (drag,
//!   Aero Snap, double click maximizes, right click opens the system menu). The share lyrics button is there only
//!   while the track has synced lyrics (`set_lyrics`, from lyrics.rs) and the `share_lyrics` plugin is on; it takes
//!   no room while hidden, so the others never move. The game mode button (a controller, game_mode.rs) keeps a
//!   pill behind it while game mode is on.
//! - With the `navigation` plugin, back and forward buttons sit left of the app name. They call the
//!   WebView2's own `GoBack`/`GoForward` (no command on the page), are dimmed and inert when there is
//!   nowhere to go (`CanGoBack`/`CanGoForward`, updated on `HistoryChanged`, which repaints only the
//!   two buttons), and appear or vanish at once with the switch, moving the app name.
//! - Right of the app name, a pill with the photo and the name of the profile in use (profiles.rs) opens the
//!   settings on Account. Its photo's ring takes the theme's first glow. It is loaded on a worker thread
//!   (`load_profile`: at the start, when it changes and on a new DPI); in a narrow window the name goes first,
//!   then the pill.
//! - The caption buttons are clicked on the non-client mouse messages, which are not passed on:
//!   DefWindowProc would draw the classic buttons over the strip.
//! - Sizes are DIPs scaled by the window's DPI; colors follow the system light/dark setting and, with
//!   the `album_color` plugin, the artwork's theme (`gfx::set_theme`, then `refresh`).
//! - WM_SIZE moves the site webview below the strip right away, through its WebView2 controller.
//! - The look is "ink in water": soft color glows on deep ink under a glass sheen, laid out from the
//!   current track's id, so every track gets its own shape. A track change flows from the old shape to
//!   the new one in `MORPH`; the glows' colors come from the artwork when `album_color` is on, and flow
//!   from the old theme to the new one the same way (the old and the new set of brushes are drawn at
//!   partial opacity, so nothing is rebuilt per frame).
//! - With the `animated_title_bar` plugin the glows also drift slowly. Performance rules: one timer
//!   (30 fps while a theme or shape flows, 20 fps for the drift alone) that runs only while there is
//!   something to move (a track change, or the drift while the
//!   window is visible, not minimized and in front; Windows animation effects do not stop it); the clock
//!   stops while paused, so it resumes where it was; only the strip is invalidated; brushes and the
//!   track's text layout are kept between frames and rebuilt only when the target, the theme, the
//!   track or the width change. A theme or shape flow also runs only while the window is on screen.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Webview, Window};
use tokio::sync::broadcast::error::RecvError;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
    COREWEBVIEW2_PHYSICAL_KEY_STATUS, ICoreWebView2Controller,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, ContainsFullScreenElementChangedEventHandler, HistoryChangedEventHandler,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ROUNDED_RECT, ID2D1BitmapBrush, ID2D1LinearGradientBrush, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetClientRect, GetWindowLongPtrW, HTCAPTION, HTCLIENT, HTCLOSE, HTMAXBUTTON, HTMINBUTTON, IsIconic,
    IsWindowVisible, IsZoomed, KillTimer, PostMessageW, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SIZE_MINIMIZED,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetTimer, SetWindowLongPtrW, SetWindowPos,
    WM_ACTIVATE, WM_APP, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOVE, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK,
    WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_PAINT, WM_SETFOCUS, WM_SETTINGCHANGE,
    WM_SHOWWINDOW, WM_SIZE, WM_SYSCOMMAND, WM_TIMER, WS_CLIPCHILDREN,
};

use crate::gfx::{self, ICON_FONT, WM_MOUSELEAVE, point, rect};
use crate::player::{Event, Player, State};
use crate::settings::Live;
use crate::{profile_picker, profiles};

/// Strip height and button width, in DIPs (the Windows 11 caption metrics).
pub const HEIGHT: f32 = 32.0;
const BUTTON: f32 = 46.0;
/// The mini player and settings buttons, left of the caption buttons with a small gap.
const SMALL: f32 = 40.0;
const GAP: f32 = 6.0;
/// Left margin of the app name (without the navigation buttons).
const NAME_LEFT: f32 = 12.0;
/// The back and forward buttons: width, and where the first one starts.
const NAV: f32 = 34.0;
const NAV_LEFT: f32 = 6.0;
/// The profile pill: its gap after the app name, its top and bottom margin, the photo in it and the widest
/// name.
const CHIP_GAP: f32 = 14.0;
const CHIP_TOP: f32 = 4.0;
const CHIP_PHOTO: f32 = 18.0;
const CHIP_NAME: f32 = 130.0;
/// What the pill must leave free for the track, or its name goes.
const CHIP_ROOM: f32 = 200.0;
const SUBCLASS_ID: usize = 0xfea7;
/// Posted by the player thread when the track changed.
const WM_TRACK: u32 = WM_APP + 2;
/// Posted to re-check whether the animation timer should run.
const WM_ANIMATE: u32 = WM_APP + 3;
/// Posted to lay the site webview out again (fullscreen entered or left).
const WM_RELAYOUT: u32 = WM_APP + 4;
/// Posted when the history changed: repaint the navigation buttons.
const WM_NAV: u32 = WM_APP + 5;
/// Posted when a window minimized during the stage is back: it leaves fullscreen.
const WM_LEAVE_FULLSCREEN: u32 = WM_APP + 6;
/// Posted when the profile's name and photo were loaded.
const WM_PROFILE: u32 = WM_APP + 7;
/// The last ones loaded.
static PROFILE: Mutex<Option<profiles::Badge>> = Mutex::new(None);
/// The window was minimized with the stage open (see WM_SIZE).
static LEAVE_ON_RESTORE: AtomicBool = AtomicBool::new(false);
const TIMER: usize = 0xfea8;
/// 30 fps while a theme or shape flows: smooth, half the repaints of 60.
const FRAME_MS: u32 = 33;
/// 20 fps for the drift alone: it is slow enough that the steps do not show.
const DRIFT_FRAME_MS: u32 = 50;
const MORPH: Duration = Duration::from_millis(700);
/// The `animated_title_bar` plugin switch.
static ANIMATED: AtomicBool = AtomicBool::new(false);
/// The `share_lyrics` plugin was on at startup, and the current track has synced lyrics.
static SHARE_ON: AtomicBool = AtomicBool::new(false);
static LYRICS_READY: AtomicBool = AtomicBool::new(false);
/// The `navigation` plugin switch, and whether the page's history has somewhere to go.
static NAV_ON: AtomicBool = AtomicBool::new(false);
static CAN_BACK: AtomicBool = AtomicBool::new(false);
static CAN_FORWARD: AtomicBool = AtomicBool::new(false);
/// The page has a fullscreen element (the player's fullscreen button): the window is fullscreen and the
/// site takes the strip's place too.
static FULLSCREEN: AtomicBool = AtomicBool::new(false);
/// The main window, for `set_lyrics`.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
const APP_NAME: &str = "feathertune";
const NAME_FONT: &str = "Segoe UI Variable Display";
const TRACK_FONT: &str = "Segoe UI Variable Text";

/// The ink below, then the four glows in drawing order with their strength (dark mode; light mode
/// softens them).
const INK_DARK: u32 = 0x120f24;
const INK_LIGHT: u32 = 0xf1eefb;
const GLOWS: [(u32, f32); 4] = [(0x6b3bf0, 0.9), (0xf0508a, 0.7), (0x22c3d6, 0.6), (0xf5a85c, 0.45)];
const CLOSE_HOVER: u32 = 0xe8435f;
/// The game mode button while it is on, on a dark and on a light strip.
const GAME_ON_DARK: u32 = 0x4ade80;
const GAME_ON_LIGHT: u32 = 0x15803d;

/// The track the strip shows and the seed of its shape.
#[derive(Default)]
struct Now {
    version: u64,
    seed: u64,
    title: String,
    artist: String,
}

impl Now {
    fn of(state: Option<&State>) -> Now {
        static VERSION: AtomicU64 = AtomicU64::new(1);
        let version = VERSION.fetch_add(1, Ordering::Relaxed);
        let Some(s) = state else { return Now { version, ..Now::default() } };
        let key = s.track.id.clone().unwrap_or_else(|| format!("{}\n{}", s.track.title, s.track.artist));
        // FNV-1a: stable across runs, so a track keeps its shape.
        let seed = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        Now { version, seed, title: s.track.title.clone(), artist: s.track.artist.clone() }
    }
}

/// One glow: center and radii as fractions of the strip's width and height.
#[derive(Clone, Copy)]
struct Glow {
    x: f32,
    y: f32,
    rx: f32,
    ry: f32,
}

fn glows(seed: u64) -> [Glow; 4] {
    // splitmix64
    let mut state = seed;
    let mut next = move || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    };
    // Each color gets its own quarter of the width (rotated per track), so they never all pool on one side.
    let shift = (seed % 4) as usize;
    std::array::from_fn(|i| {
        let slot = ((i + shift) % 4) as f32;
        Glow {
            x: (slot + 0.15 + 0.7 * next()) / 4.0,
            y: -0.3 + 1.6 * next(),
            rx: 0.12 + 0.16 * next(),
            ry: 1.2 + next(),
        }
    })
}

fn mix(a: Glow, b: Glow, t: f32) -> Glow {
    let m = |p: f32, q: f32| p + (q - p) * t;
    Glow { x: m(a.x, b.x), y: m(a.y, b.y), rx: m(a.rx, b.rx), ry: m(a.ry, b.ry) }
}

/// The slow drift of glow `i` at `time` seconds: each glow sways and breathes at its own pace
/// (periods of 12 to 21 s), so the pattern never visibly repeats.
fn drift(g: Glow, i: usize, time: f32) -> Glow {
    const SPEED: [f32; 4] = [0.52, 0.41, 0.6, 0.3];
    let (w, phase) = (SPEED[i], i as f32 * 1.7);
    Glow {
        x: g.x + 0.05 * (time * w + phase).sin(),
        y: g.y + 0.35 * (time * w * 0.8 + phase * 1.3).sin(),
        rx: g.rx * (1.0 + 0.12 * (time * w * 1.3 + phase).sin()),
        ry: g.ry * (1.0 + 0.1 * (time * w * 0.7 + phase).cos()),
    }
}

/// Glass and text brushes, kept between frames and rebuilt with the render target or on a light/dark
/// change.
struct Brushes {
    generation: u32,
    dark: bool,
    sheen: ID2D1LinearGradientBrush,
    /// The artist's color in the track line (a drawing effect of its layout).
    dim: ID2D1SolidColorBrush,
    /// The ring of the profile's photo.
    ring: ID2D1SolidColorBrush,
}

impl Brushes {
    fn new(c: &gfx::Canvas, dark: bool) -> Option<Brushes> {
        let sheen = if dark { 0.10 } else { 0.45 };
        let sheen =
            c.linear(point(0.0, 0.0), point(0.0, HEIGHT * 0.55), gfx::rgba(0xffffff, sheen), gfx::rgba(0xffffff, 0.0))?;
        let (dim, ring) = (c.solid(gfx::rgb(0))?, c.solid(gfx::rgb(0))?);
        Some(Brushes { generation: c.generation, dark, sheen, dim, ring })
    }
}

/// The profile pill, made when the profile is loaded.
struct Chip {
    badge: profiles::Badge,
    name: IDWriteTextLayout,
    name_width: f32,
    /// The photo, with the generation of the target it was made on.
    photo: Option<(u32, ID2D1BitmapBrush)>,
}

impl Chip {
    fn new(format: &IDWriteTextFormat, badge: profiles::Badge) -> Option<Chip> {
        let name = gfx::text_layout(&badge.name, format, CHIP_NAME, HEIGHT).ok()?;
        let name_width = text_width(&name).min(CHIP_NAME);
        Some(Chip { badge, name, name_width, photo: None })
    }

    /// Where the pill goes, between the app name (which ends at `left`) and the buttons (from `right`), and
    /// whether the name fits in it. `None`: no room.
    fn place(&self, left: f32, right: f32) -> Option<(D2D_RECT_F, bool)> {
        let left = left + CHIP_GAP;
        let height = HEIGHT - 2.0 * CHIP_TOP;
        let full = left + height + 4.0 + self.name_width + 11.0;
        let (end, named) = if right - full >= CHIP_ROOM { (full, true) } else { (left + height, false) };
        (end + 8.0 <= right).then(|| (rect(left, CHIP_TOP, end, HEIGHT - CHIP_TOP), named))
    }
}

fn text_width(layout: &IDWriteTextLayout) -> f32 {
    let mut metrics = DWRITE_TEXT_METRICS::default();
    match unsafe { layout.GetMetrics(&mut metrics) } {
        Ok(()) => metrics.widthIncludingTrailingWhitespace.ceil(),
        Err(_) => 0.0,
    }
}

/// Loads the profile's name and photo for the pill, on a worker thread (the photo is decoded with WIC).
pub fn load_profile() {
    let hwnd = WINDOW.load(Ordering::Relaxed);
    if hwnd == 0 {
        return;
    }
    std::thread::spawn(move || {
        // One at a time, so the last to read is the last to be shown.
        static LOADING: Mutex<()> = Mutex::new(());
        let _guard = LOADING.lock().unwrap_or_else(|e| e.into_inner());
        let side = (CHIP_PHOTO * gfx::scale(HWND(hwnd as _))).round().max(1.0) as u32;
        let badge = profiles::badge(side);
        *PROFILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(badge);
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as _)), WM_PROFILE, WPARAM(0), LPARAM(0));
        }
    });
}

/// The current track line, kept until the track, the width or the brushes change.
struct TrackLine {
    key: (u64, u32, u32, u32),
    layout: IDWriteTextLayout,
    left: f32,
}

impl TrackLine {
    /// The title in semibold, then the artist dimmed, centered between `left` (after the app name and the
    /// profile) and `right` (before the buttons). None while nothing plays or the window is too narrow.
    fn new(
        format: &IDWriteTextFormat,
        title: &str,
        artist: &str,
        left: f32,
        right: f32,
        dim: &ID2D1SolidColorBrush,
    ) -> Option<Self> {
        if title.is_empty() || right - left < 80.0 {
            return None;
        }
        let line = if artist.is_empty() { title.to_string() } else { format!("{title}    {artist}") };
        let title_len = title.encode_utf16().count() as u32;
        let total = line.encode_utf16().count() as u32;
        let layout = gfx::text_layout(&line, format, right - left, HEIGHT).ok()?;
        unsafe {
            let _ = layout
                .SetFontWeight(DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_RANGE { startPosition: 0, length: title_len });
            if total > title_len {
                let _ = layout
                    .SetDrawingEffect(dim, DWRITE_TEXT_RANGE { startPosition: title_len, length: total - title_len });
            }
        }
        Some(TrackLine { key: Default::default(), layout, left })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Back,
    Forward,
    /// The profile pill, placed on its own (`Chip::place`): it is not in `BUTTONS`.
    Profile,
    Share,
    Stage,
    Game,
    MiniPlayer,
    Settings,
    Minimize,
    Maximize,
    Close,
}

struct TitleBar {
    window: Window,
    controller: ICoreWebView2Controller,
    surface: gfx::Surface,
    /// Cached layout of `APP_NAME` so it is shaped once instead of every animation frame.
    name_layout: Option<IDWriteTextLayout>,
    track: IDWriteTextFormat,
    icons: IDWriteTextFormat,
    /// Our buttons' glyphs: larger than the caption glyphs, which keep the Windows size.
    big_icons: IDWriteTextFormat,
    now: Arc<Mutex<Now>>,
    /// The shape flows from `from` to `to` while `morph` runs.
    from: u64,
    to: u64,
    morph: Option<Instant>,
    /// Seconds of drift so far; advances only while the timer runs.
    time: f32,
    last_frame: Option<Instant>,
    /// The frame timer's interval while it runs.
    ticking: Option<u32>,
    brushes: Option<Brushes>,
    /// Low-res compatible target (128×16 px) that renders the soft radial glows and upscales smoothly.
    glow_strip: gfx::GlowStrip,
    /// Bumped when `brushes` is rebuilt (the track line holds one of them).
    brushes_id: u32,
    line: Option<TrackLine>,
    /// The width of the app name.
    name_width: f32,
    chip: Option<Chip>,
    chip_name: IDWriteTextFormat,
    initial: IDWriteTextFormat,
    active: bool,
    hover: Option<Button>,
    pressed: Option<Button>,
    /// Leave tracking requested, and whether for the non-client area.
    tracking: Option<bool>,
}

type Cell = RefCell<TitleBar>;

fn with_bar<R>(data: usize, f: impl FnOnce(&mut TitleBar) -> R) -> Option<R> {
    let ptr = data as *const Cell;
    if ptr.is_null() {
        return None;
    }
    let mut guard = unsafe { &*ptr }.try_borrow_mut().ok()?;
    Some(f(&mut guard))
}

/// Subclasses the main window and lays the site webview out below the strip.
pub fn install(app: &AppHandle, window: &Window, site: &Webview) -> tauri::Result<()> {
    let hwnd = window.hwnd()?.0 as isize;
    let window = window.clone();
    let fullscreen_window = window.clone();
    ANIMATED.store(app.state::<Live>().plugin("animated_title_bar"), Ordering::Relaxed);
    SHARE_ON.store(app.state::<Live>().plugin("share_lyrics"), Ordering::Relaxed);
    NAV_ON.store(app.state::<Live>().plugin("navigation"), Ordering::Relaxed);
    WINDOW.store(hwnd, Ordering::Relaxed);
    let player = app.state::<Player>();
    let now = Arc::new(Mutex::new(Now::of(player.current().as_ref())));
    let seed = now.lock().unwrap().seed;
    let (shared, mut rx) = (now.clone(), player.subscribe());
    std::thread::spawn(move || {
        loop {
            match rx.blocking_recv() {
                Ok(Event::Track(state)) => {
                    *shared.lock().unwrap() = Now::of(Some(&state));
                    unsafe {
                        let _ = PostMessageW(Some(HWND(hwnd as _)), WM_TRACK, WPARAM(0), LPARAM(0));
                    }
                }
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            }
        }
    });
    site.with_webview(move |wv| {
        let hwnd = HWND(hwnd as _);
        let formats = (
            gfx::text_format(NAME_FONT, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING),
            gfx::text_format(TRACK_FONT, 12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER),
            gfx::text_format(ICON_FONT, 10.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER),
            gfx::text_format(ICON_FONT, 14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER),
            gfx::text_format(TRACK_FONT, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING),
            gfx::text_format(NAME_FONT, 10.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER),
        );
        let (Ok(name), Ok(track), Ok(icons), Ok(big_icons), Ok(chip_name), Ok(initial)) = formats else {
            eprintln!("title bar: DirectWrite unavailable");
            return;
        };
        let name_layout = gfx::text_layout(APP_NAME, &name, 140.0, HEIGHT).ok();
        let name_width = name_layout.as_ref().map_or(140.0, text_width);
        let controller = wv.controller();
        let bar = Box::new(RefCell::new(TitleBar {
            window,
            controller: controller.clone(),
            surface: gfx::Surface::default(),
            name_layout,
            track,
            icons,
            big_icons,
            now,
            from: seed,
            to: seed,
            morph: None,
            time: 0.0,
            last_frame: None,
            ticking: None,
            brushes: None,
            glow_strip: gfx::GlowStrip::default(),
            brushes_id: 0,
            line: None,
            name_width,
            chip: None,
            chip_name,
            initial,
            active: true,
            hover: None,
            pressed: None,
            tracking: None,
        }));
        unsafe {
            // The strip's paint must never cover the webview.
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            SetWindowLongPtrW(hwnd, GWL_STYLE, style | WS_CLIPCHILDREN.0 as isize);
            let ptr = Box::into_raw(bar) as usize;
            if !SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, ptr).as_bool() {
                eprintln!("title bar: SetWindowSubclass failed");
                drop(Box::from_raw(ptr as *mut Cell));
                return;
            }
            relayout_controller(&controller, hwnd);
            load_profile();
            // The player's fullscreen button: without this the page fills only the webview, and if it
            // never gets its Esc the bar of the player stays hidden.
            if let Ok(core) = controller.CoreWebView2() {
                let app = fullscreen_window.app_handle().clone();
                let stage_app = app.clone();
                // The stage's leave button enters and leaves the page's fullscreen, so its end closes the stage.
                let handler = ContainsFullScreenElementChangedEventHandler::create(Box::new(move |core, _| {
                    let mut on = windows_core::BOOL::default();
                    if let Some(core) = core {
                        core.ContainsFullScreenElement(&mut on)?;
                    }
                    let full = on.as_bool();
                    if !full && crate::stage::is_open() {
                        crate::stage::close(&stage_app);
                    }
                    if !full && fullscreen_window.hwnd().ok().is_some_and(|h| IsIconic(HWND(h.0)).as_bool()) {
                        FULLSCREEN.store(false, Ordering::Relaxed);
                        LEAVE_ON_RESTORE.store(true, Ordering::Relaxed);
                    } else {
                        set_fullscreen(&fullscreen_window, full);
                    }
                    Ok(())
                }));
                let mut token = 0;
                let _ = core.add_ContainsFullScreenElementChanged(&handler, &mut token);
                // Esc leaves the stage. WebView2 always reports Esc as an accelerator key; it is taken from
                // the page only while the stage is open (one key press: no autorepeat, no key-up).
                let keys = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let (mut kind, mut key) = (COREWEBVIEW2_KEY_EVENT_KIND::default(), 0u32);
                    let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
                    args.KeyEventKind(&mut kind)?;
                    args.VirtualKey(&mut key)?;
                    args.PhysicalKeyStatus(&mut status)?;
                    if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        && key == u32::from(VK_ESCAPE.0)
                        && !status.WasKeyDown.as_bool()
                        && crate::stage::is_open()
                    {
                        args.SetHandled(true)?;
                        crate::stage::close(&app);
                    }
                    Ok(())
                }));
                let mut token = 0;
                let _ = wv.controller().add_AcceleratorKeyPressed(&keys, &mut token);
                // The history, for the back and forward buttons.
                let history = HistoryChangedEventHandler::create(Box::new(move |core, _| {
                    if let Some(core) = core {
                        let (mut back, mut forward) = (windows_core::BOOL::default(), windows_core::BOOL::default());
                        core.CanGoBack(&mut back)?;
                        core.CanGoForward(&mut forward)?;
                        let back_changed = CAN_BACK.swap(back.as_bool(), Ordering::Relaxed) != back.as_bool();
                        let forward_changed =
                            CAN_FORWARD.swap(forward.as_bool(), Ordering::Relaxed) != forward.as_bool();
                        if back_changed || forward_changed {
                            PostMessageW(Some(hwnd), WM_NAV, WPARAM(0), LPARAM(0))?;
                        }
                    }
                    Ok(())
                }));
                let mut token = 0;
                let _ = core.add_HistoryChanged(&history, &mut token);
            }
        }
    })
}

/// Makes the window (and the site, which then also takes the strip's place) fullscreen or back: the
/// player's fullscreen button, and the stage (stage.rs). The flag is set before the window changes, so the
/// WM_NCCALCSIZE and WM_SIZE that change brings already see it; the window's own state decides whether it
/// changes (a flag left behind by an earlier path must not skip it), and the site is laid out again
/// either way.
pub(crate) fn is_fullscreen() -> bool {
    FULLSCREEN.load(Ordering::Relaxed)
}

pub(crate) fn set_fullscreen(window: &Window, on: bool) {
    FULLSCREEN.store(on, Ordering::Relaxed);
    if window.is_fullscreen().ok() != Some(on) {
        let _ = window.set_fullscreen(on);
    }
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd.0)), WM_RELAYOUT, WPARAM(0), LPARAM(0));
        }
    }
}

/// The strip is not shown: the window is fullscreen, or the stage is open (which makes it fullscreen; its
/// layer must never sit under the strip, whatever order the window's messages come in).
fn strip_hidden() -> bool {
    FULLSCREEN.load(Ordering::Relaxed) || crate::stage::is_open()
}

/// Turns the drift on or off (the `animated_title_bar` switch).
pub fn set_animated(app: &AppHandle, on: bool) {
    ANIMATED.store(on, Ordering::Relaxed);
    if let Some(window) = app.get_window("main")
        && let Ok(hwnd) = window.hwnd()
    {
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd.0)), WM_ANIMATE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Shows or hides the back and forward buttons (the `navigation` switch).
pub fn set_navigation(app: &AppHandle, on: bool) {
    NAV_ON.store(on, Ordering::Relaxed);
    set_animated(app, ANIMATED.load(Ordering::Relaxed));
}

/// Shows or hides the share lyrics button: whether the current track has synced lyrics. Any thread.
pub fn set_lyrics(ready: bool) {
    if LYRICS_READY.swap(ready, Ordering::Relaxed) != ready {
        let hwnd = WINDOW.load(Ordering::Relaxed);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as _)), WM_ANIMATE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Repaints the strip and starts the flow to a new theme (after `gfx::set_theme`). Any thread.
pub fn refresh(app: &AppHandle) {
    set_animated(app, ANIMATED.load(Ordering::Relaxed));
}

fn invalidate(hwnd: HWND) {
    let height = (HEIGHT * gfx::scale(hwnd)).round() as i32;
    let mut client = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut client);
        let strip = RECT { bottom: height, ..client };
        let _ = InvalidateRect(Some(hwnd), Some(&strip), false);
    }
}

/// Repaints only the region of the two navigation buttons.
fn invalidate_nav(hwnd: HWND) {
    let scale = gfx::scale(hwnd);
    let region = RECT {
        left: (NAV_LEFT * scale).floor() as i32,
        top: 0,
        right: ((NAV_LEFT + 2.0 * NAV) * scale).ceil() as i32,
        bottom: (HEIGHT * scale).round() as i32,
    };
    unsafe {
        let _ = InvalidateRect(Some(hwnd), Some(&region), false);
    }
}

/// The site webview takes the client area below the strip.
fn layout_controller(controller: &ICoreWebView2Controller, hwnd: HWND, width: i32, height: i32) {
    let top = if strip_hidden() { 0 } else { ((HEIGHT * gfx::scale(hwnd)).round() as i32).min(height) };
    unsafe {
        let _ = controller.SetBounds(RECT { left: 0, top: 0, right: width, bottom: height - top });
        let mut container = HWND::default();
        if controller.ParentWindow(&mut container).is_ok() {
            let _ = SetWindowPos(container, None, 0, top, width, height - top, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    invalidate(hwnd);
}

/// `layout_controller` for the window's current client area (the size, DPI or strip changed without a
/// `WM_SIZE` of its own).
fn relayout_controller(controller: &ICoreWebView2Controller, hwnd: HWND) {
    let mut client = RECT::default();
    unsafe {
        if IsIconic(hwnd).as_bool() || GetClientRect(hwnd, &mut client).is_err() {
            return;
        }
    }
    if client.right > 0 && client.bottom > 0 {
        layout_controller(controller, hwnd, client.right, client.bottom);
    }
}

fn click(hwnd: HWND, window: &Window, controller: &ICoreWebView2Controller, button: Button) {
    let command = |c: u32| unsafe {
        let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(c as usize), LPARAM(0));
    };
    let history = |back: bool| unsafe {
        if let Ok(core) = controller.CoreWebView2() {
            let _ = if back { core.GoBack() } else { core.GoForward() };
        }
    };
    match button {
        Button::Back if CAN_BACK.load(Ordering::Relaxed) => history(true),
        Button::Forward if CAN_FORWARD.load(Ordering::Relaxed) => history(false),
        Button::Back | Button::Forward => {}
        Button::Profile => crate::settings_window::open_account(window.app_handle()),
        Button::Share => crate::share_lyrics::open(window.app_handle()),
        Button::Stage => crate::stage::open(window.app_handle()),
        Button::Game => crate::game_mode::toggle(window.app_handle()),
        Button::MiniPlayer => crate::miniplayer::toggle(window.app_handle()),
        Button::Settings => crate::settings_window::open(window.app_handle()),
        Button::Minimize => command(SC_MINIMIZE),
        Button::Maximize if unsafe { IsZoomed(hwnd) }.as_bool() => command(SC_RESTORE),
        Button::Maximize => command(SC_MAXIMIZE),
        // The app's close: hide to the tray (main.rs).
        Button::Close => unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        },
    }
}

impl TitleBar {
    fn mini_shown(&self) -> bool {
        self.window.app_handle().state::<Live>().plugin("mini_player")
    }

    /// The button under a point of the strip, in DIPs.
    fn hit(&self, x: f32, y: f32, width: f32) -> Option<Button> {
        if !(0.0..HEIGHT).contains(&y) {
            return None;
        }
        let mini = self.mini_shown();
        if self.place_chip(width, mini).is_some_and(|(r, _)| (r.left..r.right).contains(&x)) {
            return Some(Button::Profile);
        }
        BUTTONS.into_iter().filter(|b| shown(*b, mini)).find(|b| {
            let left = button_left(*b, width, mini);
            (left..left + button_width(*b)).contains(&x)
        })
    }

    fn place_chip(&self, width: f32, mini: bool) -> Option<(D2D_RECT_F, bool)> {
        self.chip.as_ref()?.place(name_left() + self.name_width, first_button_left(width, mini))
    }

    /// The profile was loaded.
    fn profile_loaded(&mut self) {
        if let Some(badge) = PROFILE.lock().unwrap_or_else(|e| e.into_inner()).take() {
            self.chip = Chip::new(&self.chip_name, badge);
        }
    }

    fn set_hover(&mut self, hwnd: HWND, hover: Option<Button>, nonclient: bool) {
        if self.tracking != Some(nonclient) && gfx::track_mouse_leave(hwnd, nonclient) {
            self.tracking = Some(nonclient);
        }
        if self.hover != hover {
            self.hover = hover;
            invalidate(hwnd);
        }
    }

    fn press(&mut self, hwnd: HWND, button: Option<Button>) {
        if self.pressed != button {
            self.pressed = button;
            invalidate(hwnd);
        }
    }

    /// A new track: start flowing to its shape (skip morph animation when unfocused/hidden).
    fn track_changed(&mut self, hwnd: HWND) {
        let on_screen = unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() } && !strip_hidden();
        let seed = self.now.lock().unwrap().seed;
        if seed != self.to {
            if self.active && on_screen {
                self.from = self.to;
                self.to = seed;
                self.morph = Some(Instant::now());
            } else {
                self.from = seed;
                self.to = seed;
                self.morph = None;
            }
        }
        self.schedule(hwnd);
        if on_screen {
            invalidate(hwnd);
        }
    }

    /// Starts or stops the frame timer: it runs only while there is something to move on screen and focused.
    fn schedule(&mut self, hwnd: HWND) {
        let on_screen = unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() } && !strip_hidden();
        if (!self.active || !on_screen) && self.morph.is_some() {
            self.from = self.to;
            self.morph = None;
        }
        let drifting = ANIMATED.load(Ordering::Relaxed) && self.active && on_screen;
        let flowing = (self.morph.is_some() || gfx::fading()) && self.active && on_screen;
        let run = match (flowing, drifting) {
            (true, _) => Some(FRAME_MS),
            (false, true) => Some(DRIFT_FRAME_MS),
            _ => None,
        };
        if run == self.ticking {
            return;
        }
        let was = self.ticking;
        self.ticking = run;
        unsafe {
            if let Some(ms) = run {
                SetTimer(Some(hwnd), TIMER, ms, None);
                if was.is_none() {
                    self.last_frame = Some(Instant::now());
                }
            } else {
                let _ = KillTimer(Some(hwnd), TIMER);
                self.last_frame = None;
            }
        }
    }

    fn tick(&mut self, hwnd: HWND) {
        let now = Instant::now();
        if let Some(last) = self.last_frame {
            // Capped, so a stalled message loop does not jump the drift.
            self.time += (now - last).as_secs_f32().min(0.1);
        }
        self.last_frame = Some(now);
        if self.morph.is_some_and(|start| start.elapsed() >= MORPH) {
            self.morph = None;
        }
        invalidate(hwnd);
        self.schedule(hwnd);
    }

    fn paint(&mut self, hwnd: HWND) {
        if strip_hidden() {
            self.surface.paint(hwnd, RECT::default(), |_| {});
            return;
        }
        let scale = gfx::scale(hwnd);
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut client);
        }
        let area = RECT { bottom: (HEIGHT * scale).round() as i32, ..client };
        let width = client.right as f32 / scale;
        let mini = self.mini_shown();
        let maximized = unsafe { IsZoomed(hwnd) }.as_bool();
        let pal = gfx::palette();
        let dark = pal.text.r > 0.5;
        let themes = gfx::blend();
        let themed = themes.to.is_some();
        // The default look, for the side of a flow that has no album theme.
        let default = gfx::Theme {
            ink: if pal.system_dark { INK_DARK } else { INK_LIGHT },
            glows: GLOWS.map(|(color, _)| color),
        };
        let (from, to) = (themes.from.unwrap_or(default), themes.to.unwrap_or(default));
        let ink = gfx::rgb(gfx::lerp_color(from.ink, to.ink, themes.t));
        let full = if themed { pal.text } else { gfx::rgb(if dark { 0xf4f2ff } else { 0x1a1530 }) };
        let text = if self.active { full } else { gfx::with_alpha(full, 0.5) };
        let strength = (if dark { 1.0 } else { 0.5 }) * if self.active { 1.0 } else { 0.45 };
        // Smoothstep of the shape flow's progress.
        let t = self.morph.map_or(1.0, |start| (start.elapsed().as_secs_f32() / MORPH.as_secs_f32()).min(1.0));
        let t = t * t * (3.0 - 2.0 * t);
        let drifting = ANIMATED.load(Ordering::Relaxed);
        let time = self.time;
        let from_glows = glows(self.from);
        let to_glows = glows(self.to);
        let glow_specs: [(f32, f32, f32, f32, f32); 4] = std::array::from_fn(|i| {
            let g = mix(from_glows[i], to_glows[i], t);
            let g = if drifting { drift(g, i, time) } else { g };
            (g.x, g.y, g.rx, g.ry, GLOWS[i].1 * strength)
        });
        let (hover, pressed) = (self.hover, self.pressed);
        let now_version = self.now.lock().unwrap().version;
        let now_ref = &self.now;
        let placed = self.place_chip(width, mini);
        let active = self.active;
        let accent = gfx::rgb(gfx::lerp_color(from.glows[0], to.glows[0], themes.t));
        let (chip, initial) = (&mut self.chip, &self.initial);
        let (name_layout, icons, big_icons, track) = (&self.name_layout, &self.icons, &self.big_icons, &self.track);
        let (brushes, brushes_id, line) = (&mut self.brushes, &mut self.brushes_id, &mut self.line);
        let glow_strip = &mut self.glow_strip;
        // The theme flow draws both sets of glows, each at its share of the opacity.
        let (layers, layer_count) =
            if from == to { ([(to, 1.0), (to, 0.0)], 1) } else { ([(from, 1.0 - themes.t), (to, themes.t)], 2) };
        self.surface.paint(hwnd, area, |c| {
            let strip = rect(0.0, 0.0, width, HEIGHT);
            if brushes.as_ref().is_none_or(|b| b.generation != c.generation || b.dark != dark) {
                *brushes = Brushes::new(c, dark);
                *brushes_id = brushes_id.wrapping_add(1);
            }
            let Some(b) = brushes.as_ref() else { return };
            if !glow_strip.draw(c, strip, ink, &layers[..layer_count], &glow_specs) {
                c.fill(strip, ink);
            }
            // Glass: a sheen on the upper half and a lit bottom edge.
            c.fill_with(rect(0.0, 0.0, width, HEIGHT * 0.55), &b.sheen);
            let edge = if dark { gfx::rgba(0xffffff, 0.09) } else { gfx::rgba(0x1a1530, 0.08) };
            c.fill(rect(0.0, HEIGHT - 1.0, width, HEIGHT), edge);
            for button in BUTTONS.into_iter().filter(|b| shown(*b, mini)) {
                let left = button_left(button, width, mini);
                let right = left + button_width(button);
                let r = rect(left, 0.0, right, HEIGHT);
                let mut glyph = if enabled(button) { text } else { gfx::with_alpha(text, 0.3) };
                // Game mode on: a green pill (also under the pointer, which is still there after the click),
                // a green glyph and a dot under it.
                let lit = button == Button::Game && crate::game_mode::is_on();
                if lit {
                    let on = if dark { GAME_ON_DARK } else { GAME_ON_LIGHT };
                    let alpha = if pressed == Some(button) {
                        0.2
                    } else if hover == Some(button) {
                        0.38
                    } else {
                        0.28
                    };
                    c.pill(rect(left + 5.0, 4.0, right - 5.0, HEIGHT - 4.0), 7.0, gfx::rgba(on, alpha));
                    let mid = (left + right) / 2.0;
                    c.pill(rect(mid - 1.5, HEIGHT - 7.5, mid + 1.5, HEIGHT - 4.5), 1.5, gfx::rgb(on));
                    glyph = gfx::rgb(on);
                } else if hover == Some(button) || pressed == Some(button) {
                    let down = pressed == Some(button);
                    let fill = match button {
                        Button::Close => gfx::rgba(CLOSE_HOVER, if down { 0.8 } else { 1.0 }),
                        _ => gfx::with_alpha(full, if down { 0.1 } else { 0.16 }),
                    };
                    c.pill(rect(left + 5.0, 4.0, right - 5.0, HEIGHT - 4.0), 7.0, fill);
                    if button == Button::Close {
                        glyph = gfx::rgb(0xffffff);
                    }
                }
                let icon = match button {
                    Button::Back => "\u{e72b}",
                    Button::Forward => "\u{e72a}",
                    Button::Share => "\u{e72d}",
                    // Slideshow: a screen with a play mark.
                    Button::Stage => "\u{e786}",
                    Button::Game => "\u{e7fc}",
                    Button::MiniPlayer => "\u{e8a7}",
                    Button::Settings => "\u{e713}",
                    Button::Minimize => "\u{e921}",
                    Button::Maximize if maximized => "\u{e923}",
                    Button::Maximize => "\u{e922}",
                    Button::Close => "\u{e8bb}",
                    // Drawn below.
                    Button::Profile => "",
                };
                c.text(icon, if ours(button) { big_icons } else { icons }, r, glyph);
            }
            let name_left = name_left();
            if let Some(layout) = name_layout {
                c.layout(layout, point(name_left, 0.0), text);
            }
            // The profile: a glass pill with its photo, ringed in the theme's color, and its name.
            if let (Some(chip), Some((r, named))) = (chip.as_mut(), placed) {
                let alpha = match () {
                    _ if pressed == Some(Button::Profile) => 0.1,
                    _ if hover == Some(Button::Profile) => 0.2,
                    _ => 0.1,
                };
                let radius = (r.bottom - r.top) / 2.0;
                c.pill(r, radius, gfx::with_alpha(full, if active { alpha } else { alpha * 0.6 }));
                let left = r.left + radius - CHIP_PHOTO / 2.0;
                let top = (HEIGHT - CHIP_PHOTO) / 2.0;
                let photo = rect(left, top, left + CHIP_PHOTO, top + CHIP_PHOTO);
                let circle = |r: D2D_RECT_F| {
                    let radius = (r.right - r.left) / 2.0;
                    D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }
                };
                if chip.photo.as_ref().is_none_or(|(generation, _)| *generation != c.generation) {
                    let made = chip.badge.photo.as_ref();
                    chip.photo = made
                        .and_then(|p| profile_picker::bitmap_brush(c, chip.badge.side, chip.badge.side, p))
                        .map(|brush| (c.generation, brush));
                }
                let opacity = if active { 1.0 } else { 0.55 };
                if let Some((_, brush)) = &chip.photo {
                    gfx::cover_brush(brush, chip.badge.side, chip.badge.side, photo);
                    unsafe {
                        brush.SetOpacity(opacity);
                        c.target.FillRoundedRectangle(&circle(photo), brush);
                    }
                } else {
                    c.pill(photo, CHIP_PHOTO / 2.0, gfx::rgba(chip.badge.color, opacity));
                    c.text(&chip.badge.initial(), initial, photo, gfx::rgba(0xffffff, opacity));
                }
                let ring = rect(photo.left - 1.0, photo.top - 1.0, photo.right + 1.0, photo.bottom + 1.0);
                unsafe {
                    b.ring.SetColor(&gfx::with_alpha(accent, opacity));
                    c.target.DrawRoundedRectangle(&circle(ring), &b.ring, 1.5, None);
                }
                if named {
                    c.layout(&chip.name, point(r.left + 2.0 * radius + 4.0, 0.0), text);
                }
            }
            let track_left = match placed {
                Some((r, _)) => (r.right + 16.0).max(name_left + 150.0),
                None => name_left + 150.0,
            };
            let track_right = first_button_left(width, mini) - 24.0;
            let key = (now_version, track_right.to_bits(), *brushes_id, track_left.to_bits());
            if line.as_ref().is_none_or(|l| l.key != key) {
                let now = now_ref.lock().unwrap();
                *line = TrackLine::new(track, &now.title, &now.artist, track_left, track_right, &b.dim)
                    .map(|l| TrackLine { key, ..l });
            }
            if let Some(l) = line.as_ref() {
                unsafe { b.dim.SetColor(&gfx::with_alpha(text, 0.6)) };
                c.layout(&l.layout, point(l.left, 0.0), text);
            }
        });
    }
}

const BUTTONS: [Button; 10] = [
    Button::Back,
    Button::Forward,
    Button::Share,
    Button::Stage,
    Button::Game,
    Button::MiniPlayer,
    Button::Settings,
    Button::Minimize,
    Button::Maximize,
    Button::Close,
];

/// Our buttons on the right side, left to right.
const RIGHT: [Button; 5] = [Button::Share, Button::Stage, Button::Game, Button::MiniPlayer, Button::Settings];

/// The buttons that are client area (ours), not caption buttons.
fn ours(b: Button) -> bool {
    matches!(
        b,
        Button::Back
            | Button::Forward
            | Button::Profile
            | Button::Share
            | Button::Stage
            | Button::Game
            | Button::MiniPlayer
            | Button::Settings
    )
}

/// The history buttons, on the left; every other button is on the right.
fn nav(b: Button) -> bool {
    matches!(b, Button::Back | Button::Forward)
}

fn shown(b: Button, mini: bool) -> bool {
    match b {
        Button::Back | Button::Forward => NAV_ON.load(Ordering::Relaxed),
        Button::Share => SHARE_ON.load(Ordering::Relaxed) && LYRICS_READY.load(Ordering::Relaxed),
        Button::Stage => crate::stage::available(),
        Button::MiniPlayer => mini,
        _ => true,
    }
}

/// Whether a click does anything: the history buttons are dimmed when there is nowhere to go, the stage
/// during game mode.
fn enabled(b: Button) -> bool {
    match b {
        Button::Back => CAN_BACK.load(Ordering::Relaxed),
        Button::Forward => CAN_FORWARD.load(Ordering::Relaxed),
        Button::Stage => !crate::game_mode::is_on(),
        _ => true,
    }
}

/// Where the app name starts: after the history buttons while they are on.
fn name_left() -> f32 {
    if NAV_ON.load(Ordering::Relaxed) { NAME_LEFT + 2.0 * NAV } else { NAME_LEFT }
}

/// Where the leftmost button on the right side of the strip starts.
fn first_button_left(width: f32, mini: bool) -> f32 {
    BUTTONS
        .into_iter()
        .filter(|b| shown(*b, mini) && !nav(*b))
        .map(|b| button_left(b, width, mini))
        .fold(width, f32::min)
}

fn button_width(b: Button) -> f32 {
    if nav(b) {
        NAV
    } else if ours(b) {
        SMALL
    } else {
        BUTTON
    }
}

fn button_left(b: Button, width: f32, mini: bool) -> f32 {
    match b {
        Button::Back => NAV_LEFT,
        Button::Forward => NAV_LEFT + NAV,
        // Not asked: `Chip::place` has it.
        Button::Profile => name_left(),
        // Each sits left of the ones after it in `RIGHT` that are shown (a hidden one takes no room).
        Button::Share | Button::Stage | Button::Game | Button::MiniPlayer | Button::Settings => {
            let at = RIGHT.iter().position(|r| *r == b).unwrap_or(0);
            let slot = 1 + RIGHT[at + 1..].iter().filter(|r| shown(**r, mini)).count();
            width - 3.0 * BUTTON - GAP - slot as f32 * SMALL
        }
        Button::Minimize => width - 3.0 * BUTTON,
        Button::Maximize => width - 2.0 * BUTTON,
        Button::Close => width - BUTTON,
    }
}

fn caption_button(hit: usize) -> Option<Button> {
    match hit as u32 {
        HTMINBUTTON => Some(Button::Minimize),
        HTMAXBUTTON => Some(Button::Maximize),
        HTCLOSE => Some(Button::Close),
        _ => None,
    }
}

fn width_dip(hwnd: HWND) -> f32 {
    let mut client = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut client);
    }
    client.right as f32 / gfx::scale(hwnd)
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => {
            let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            if result.0 as u32 != HTCLIENT {
                return result;
            }
            let (x, y) = gfx::screen_dip(hwnd, lparam);
            if y >= HEIGHT || strip_hidden() {
                return result;
            }
            let hit = with_bar(data, |bar| bar.hit(x, y, width_dip(hwnd))).flatten();
            let code = match hit {
                Some(Button::Minimize) => HTMINBUTTON,
                Some(Button::Maximize) => HTMAXBUTTON,
                Some(Button::Close) => HTCLOSE,
                Some(_) => HTCLIENT,
                None => HTCAPTION,
            };
            return LRESULT(code as isize);
        }
        WM_NCMOUSEMOVE => {
            with_bar(data, |bar| bar.set_hover(hwnd, caption_button(wparam.0), true));
        }
        WM_MOUSEMOVE => {
            let (x, y) = gfx::client_dip(hwnd, lparam);
            with_bar(data, |bar| {
                let hover = bar.hit(x, y, width_dip(hwnd)).filter(|b| ours(*b) && enabled(*b));
                bar.set_hover(hwnd, hover, false);
            });
        }
        WM_NCMOUSELEAVE | WM_MOUSELEAVE => {
            let from_nc = msg == WM_NCMOUSELEAVE;
            with_bar(data, |bar| {
                if bar.tracking == Some(from_nc) {
                    bar.tracking = None;
                    if bar.hover.take().is_some() | bar.pressed.take().is_some() {
                        invalidate(hwnd);
                    }
                }
            });
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
            if let Some(b) = caption_button(wparam.0) {
                with_bar(data, |bar| bar.press(hwnd, Some(b)));
                return LRESULT(0);
            }
        }
        WM_NCLBUTTONUP => {
            let hit = caption_button(wparam.0);
            let action = with_bar(data, |bar| {
                let clicked = hit.filter(|b| bar.pressed == Some(*b));
                bar.press(hwnd, None);
                clicked.map(|b| (bar.window.clone(), bar.controller.clone(), b))
            })
            .flatten();
            if let Some((window, controller, b)) = action {
                click(hwnd, &window, &controller, b);
                return LRESULT(0);
            }
            if hit.is_some() {
                return LRESULT(0);
            }
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (x, y) = gfx::client_dip(hwnd, lparam);
            let handled = with_bar(data, |bar| {
                if let Some(b) = bar.hit(x, y, width_dip(hwnd)).filter(|b| ours(*b)) {
                    if enabled(b) {
                        bar.press(hwnd, Some(b));
                    }
                    true
                } else {
                    false
                }
            });
            if handled == Some(true) {
                return LRESULT(0);
            }
        }
        WM_LBUTTONUP => {
            let (x, y) = gfx::client_dip(hwnd, lparam);
            let action = with_bar(data, |bar| {
                let hit = bar.hit(x, y, width_dip(hwnd)).filter(|b| ours(*b));
                let clicked = hit.filter(|b| enabled(*b) && bar.pressed == Some(*b));
                bar.press(hwnd, None);
                (hit.is_some(), clicked.map(|b| (bar.window.clone(), bar.controller.clone(), b)))
            });
            if let Some((on_button, Some((window, controller, b)))) = action {
                click(hwnd, &window, &controller, b);
                if on_button {
                    return LRESULT(0);
                }
            } else if let Some((true, None)) = action {
                return LRESULT(0);
            }
        }
        WM_PAINT => {
            with_bar(data, |bar| bar.paint(hwnd));
            return LRESULT(0);
        }
        WM_TRACK => {
            with_bar(data, |bar| bar.track_changed(hwnd));
            return LRESULT(0);
        }
        WM_TIMER if wparam.0 == TIMER => {
            with_bar(data, |bar| bar.tick(hwnd));
            return LRESULT(0);
        }
        WM_NAV => {
            with_bar(data, |bar| {
                if bar.hover.is_some_and(|b| nav(b) && !enabled(b)) {
                    bar.hover = None;
                }
            });
            invalidate_nav(hwnd);
            return LRESULT(0);
        }
        WM_PROFILE => {
            with_bar(data, TitleBar::profile_loaded);
            invalidate(hwnd);
            return LRESULT(0);
        }
        WM_ANIMATE => {
            with_bar(data, |bar| bar.schedule(hwnd));
            invalidate(hwnd);
            return LRESULT(0);
        }
        // Shown or hidden (the tray): IsWindowVisible changes after this message, so check later.
        WM_SHOWWINDOW => {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_ANIMATE, WPARAM(0), LPARAM(0));
            }
            if wparam.0 != 0
                && let Some(controller) = with_bar(data, |bar| bar.controller.clone())
            {
                relayout_controller(&controller, hwnd);
            }
        }
        // The window got its new size from the layer below; the strip's height changed with the DPI.
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            if let Some(controller) = with_bar(data, |bar| bar.controller.clone()) {
                relayout_controller(&controller, hwnd);
            }
            if msg == WM_DPICHANGED {
                load_profile();
            }
            return result;
        }
        WM_SETTINGCHANGE => {
            gfx::refresh_dark_mode();
            invalidate(hwnd);
        }
        // In fullscreen the client area is the whole window. tao keeps a maximized undecorated window's
        // client area to the monitor's work area (so it does not cover the taskbar) even in borderless
        // fullscreen, which left the taskbar's height at the bottom outside the site, showing stale pixels.
        WM_NCCALCSIZE if wparam.0 != 0 && FULLSCREEN.load(Ordering::Relaxed) => return LRESULT(0),
        WM_RELAYOUT => {
            // The frame again (WM_NCCALCSIZE above), in case the window's size did not change with the flag.
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            if let Some(controller) = with_bar(data, |bar| {
                bar.schedule(hwnd);
                bar.controller.clone()
            }) {
                relayout_controller(&controller, hwnd);
            }
            invalidate(hwnd);
            return LRESULT(0);
        }
        WM_SIZE => {
            let app = with_bar(data, |bar| bar.window.app_handle().clone());
            if wparam.0 != SIZE_MINIMIZED as usize {
                if let Some(app) = &app {
                    crate::set_minimized(app, false);
                }
                if let Some(controller) = with_bar(data, |bar| bar.controller.clone()) {
                    layout_controller(
                        &controller,
                        hwnd,
                        (lparam.0 & 0xffff) as i32,
                        ((lparam.0 >> 16) & 0xffff) as i32,
                    );
                }
                if LEAVE_ON_RESTORE.swap(false, Ordering::Relaxed) && !crate::stage::is_open() {
                    unsafe {
                        let _ = PostMessageW(Some(hwnd), WM_LEAVE_FULLSCREEN, WPARAM(0), LPARAM(0));
                    }
                }
            } else if let Some(app) = &app {
                if crate::stage::close_page(app) {
                    // Minimized: the stage ends, and the window leaves fullscreen once it is back (leaving it
                    // now would restore it: tao puts the saved placement back).
                    LEAVE_ON_RESTORE.store(true, Ordering::Relaxed);
                }
                crate::set_minimized(app, true);
            }
            with_bar(data, |bar| bar.schedule(hwnd));
        }
        WM_LEAVE_FULLSCREEN => {
            if let Some(window) = with_bar(data, |bar| bar.window.clone()) {
                set_fullscreen(&window, false);
            }
            return LRESULT(0);
        }
        WM_MOVE => {
            if let Some(controller) = with_bar(data, |bar| bar.controller.clone()) {
                unsafe {
                    let _ = controller.NotifyParentWindowPositionChanged();
                }
            }
        }
        WM_NCACTIVATE => {
            with_bar(data, |bar| {
                bar.active = wparam.0 != 0;
                bar.schedule(hwnd);
            });
            invalidate(hwnd);
        }
        WM_ACTIVATE => invalidate(hwnd),
        WM_SETFOCUS => {
            // The window got the focus itself (Alt+Tab, the taskbar): hand it to the page.
            let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            if let Some(controller) = with_bar(data, |bar| bar.controller.clone()) {
                unsafe {
                    let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            return result;
        }
        WM_NCDESTROY => unsafe {
            let _ = KillTimer(Some(hwnd), TIMER);
            let _ = RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID);
            drop(Box::from_raw(data as *mut Cell));
        },
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
