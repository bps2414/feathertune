//! Profile picker: a native window (Direct2D) that asks which profile to open, before anything of the
//! app exists (no webview, no event loop): `ask` runs its own message loop and returns the answer.
//!
//! - The banner of the selected profile fills the window, dithered into four of its colors (`[effect]`
//!   in profiles.toml: dither, glass or none; glass shows the banner smooth); the profiles are on a
//!   frosted shelf over it, whose blur is a small picture made once.
//! - The pictures are decoded and dithered once, on a worker thread (the decoder's COM apartment must
//!   not be the main thread's). Until they are there the window is plain ink.
//! - A change of profile dissolves by the dither's own pattern (glass: a crossfade) for `DISSOLVE`, on one
//!   timer that runs only then; with the effect off nothing moves.
//! - Arrows, Home, End, Tab, Space, Enter and Esc work; the window's title says the selection, which is
//!   what a screen reader reads.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_BITMAP_PROPERTIES, D2D1_ROUNDED_RECT, ID2D1Bitmap,
    ID2D1BitmapBrush, ID2D1LinearGradientBrush, ID2D1RadialGradientBrush, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetClientRect, GetCursorPos, GetMessageW, GetWindowLongPtrW, HTCAPTION, HTCLIENT,
    IDC_ARROW, KillTimer, LoadCursorW, LoadIconW, MSG, PostMessageW, RegisterClassExW, SW_SHOW, SWP_NOACTIVATE,
    SWP_NOZORDER, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    TranslateMessage, WINDOW_EX_STYLE, WM_APP, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE, WM_NCDESTROY, WM_NCHITTEST, WM_NCMOUSEMOVE, WM_PAINT,
    WM_TIMER, WNDCLASSEXW, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
};
use windows::core::{HSTRING, PCWSTR, Result, w};

use crate::gfx::{self, ICON_FONT, TEXT_FONT, WM_MOUSELEAVE, point, rect};
use crate::i18n::{t, tf};
use crate::profiles::{self, List};
use crate::{album_color, artwork};

pub const CLASS: PCWSTR = w!("feathertune-profile-picker");
const NAME_FONT: &str = "Segoe UI Variable Display";
/// The icon `tauri-build` puts in the exe.
const ICON: u16 = 32512;
const WM_LOADED: u32 = WM_APP + 5;
const TIMER: usize = 0xfea7;
/// 30 fps, like the title bar.
const FRAME_MS: u32 = 33;
const DISSOLVE: Duration = Duration::from_millis(380);

/// The window, in DIPs, and what is on it.
const WIDTH: f32 = 760.0;
const HEIGHT: f32 = 480.0;
const SHELF: D2D_RECT_F = rect(16.0, 282.0, WIDTH - 16.0, HEIGHT - 16.0);
const SHELF_RADIUS: f32 = 14.0;
const PLATE_W: f32 = 108.0;
const PLATE_H: f32 = 112.0;
const PLATE_STEP: f32 = 114.0;
const PLATES_LEFT: f32 = 36.0;
const PLATES_TOP: f32 = SHELF.top + 12.0;
/// Plates that fit; more are scrolled to.
const FIT: usize = 6;
const PHOTO: f32 = 64.0;
const PHOTO_RADIUS: f32 = 12.0;
const CLOSE: D2D_RECT_F = rect(WIDTH - 46.0, 0.0, WIDTH, 32.0);
const ASK: D2D_RECT_F = rect(30.0, SHELF.bottom - 44.0, 330.0, SHELF.bottom - 12.0);
const OPEN: D2D_RECT_F = rect(SHELF.right - 126.0, SHELF.bottom - 46.0, SHELF.right - 14.0, SHELF.bottom - 12.0);
/// A dither cell, in DIPs (whole pixels of the screen).
const CELL: f32 = 3.0;
/// The blurred picture behind the shelf.
const BLUR_SIZE: (u32, u32) = (95, 60);
const INK: u32 = 0x120f24;
const TEXT: u32 = 0xf4f2ff;

pub struct Answer {
    /// `None`: a new profile.
    pub id: Option<String>,
    /// Ask at every start.
    pub ask: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Effect {
    Dither,
    Glass,
    Plain,
}

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Close,
    Plate(usize),
    Ask,
    Open,
}

/// What the keyboard is on.
#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Plates,
    Ask,
    Open,
}

/// A profile's pictures, premultiplied BGRA.
struct Pictures {
    /// `width` × `height` pixels, the client area.
    banner: Vec<u8>,
    width: u32,
    height: u32,
    /// `BLUR_SIZE`.
    blur: Vec<u8>,
    /// `side` × `side`.
    photo: Option<Vec<u8>>,
    side: u32,
}

struct Item {
    id: String,
    name: String,
    detail: String,
    color: u32,
    pictures: Option<Pictures>,
    banner: Option<ID2D1Bitmap>,
    blur: Option<ID2D1BitmapBrush>,
    photo: Option<ID2D1BitmapBrush>,
}

/// Brushes of the target they were made on.
#[derive(Default)]
struct Brushes {
    generation: u32,
    /// The two banners of a dissolve, mixed.
    mix: Option<ID2D1Bitmap>,
    shade: Option<ID2D1LinearGradientBrush>,
    glow: Option<ID2D1RadialGradientBrush>,
    edge: Option<ID2D1SolidColorBrush>,
    ring: Option<ID2D1SolidColorBrush>,
}

struct Picker {
    root: PathBuf,
    list: List,
    effect: Effect,
    items: Vec<Item>,
    /// There is room for another profile: a plate after the profiles.
    can_add: bool,
    ask: bool,
    /// The plate selected, and the profile whose banner is shown (a new profile has none).
    selected: usize,
    shown: usize,
    /// The first plate on the shelf.
    first: usize,
    hover: Option<Target>,
    tracking: bool,
    /// `None` until the keyboard is used: no ring.
    focus: Option<Focus>,
    /// The profile the banner dissolves from.
    dissolve: Option<(usize, Instant)>,
    mix: Vec<u8>,
    surface: gfx::Surface,
    brushes: Brushes,
    title: IDWriteTextFormat,
    text: IDWriteTextFormat,
    center: IDWriteTextFormat,
    strong: IDWriteTextFormat,
    initial: IDWriteTextFormat,
    icons: IDWriteTextFormat,
}

/// The open window, 0 when closed.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static ANSWER: Mutex<Option<Answer>> = Mutex::new(None);
/// Pictures on their way to the window: (load, item, pictures). Only those of the last load count.
static LOADED: Mutex<Vec<(u32, usize, Pictures)>> = Mutex::new(Vec::new());
static LOAD: AtomicU32 = AtomicU32::new(0);

/// Shows the picker and waits for the answer (`None`: closed). Main thread, before the event loop.
pub fn ask(root: &Path, list: &List) -> Result<Option<Answer>> {
    unsafe {
        // The event loop sets the same later; it comes after this window.
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        create(root, list)?;
        let mut msg = MSG::default();
        while WINDOW.load(Ordering::Relaxed) != 0 && GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    // Whatever is still being loaded is for nobody.
    LOAD.fetch_add(1, Ordering::Relaxed);
    LOADED.lock().unwrap().clear();
    Ok(ANSWER.lock().unwrap().take())
}

fn detail(list: &List, p: &profiles::Profile) -> String {
    match profiles::days_ago(p) {
        None => t("Not used yet").into(),
        Some(_) if p.id == list.last => t("Last used").into(),
        Some(0) => t("Used less than a day ago").into(),
        Some(1) => t("Used a day ago").into(),
        Some(n) => tf("Used {} days ago", &[&n.to_string()]),
    }
}

unsafe fn create(root: &Path, list: &List) -> Result<()> {
    static REGISTER: Once = Once::new();
    let instance = unsafe { GetModuleHandleW(None)? };
    REGISTER.call_once(|| unsafe {
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hIcon: LoadIconW(Some(instance.into()), PCWSTR(ICON as usize as *const u16)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&wc);
    });
    let font = |family, size, weight, align| gfx::text_format(family, size, weight, align);
    let (normal, semi) = (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    let (left, center) = (DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_CENTER);
    let items: Vec<Item> = list
        .profiles
        .iter()
        .map(|p| Item {
            id: p.id.clone(),
            name: p.title(),
            detail: detail(list, p),
            color: album_color::hue_ramp(f32::from(p.hue))[1],
            pictures: None,
            banner: None,
            blur: None,
            photo: None,
        })
        .collect();
    let selected = items.iter().position(|i| i.id == list.last).unwrap_or(0);
    let mut picker = Picker {
        root: root.to_owned(),
        list: list.clone(),
        effect: match list.effect.as_str() {
            "glass" => Effect::Glass,
            "none" => Effect::Plain,
            _ => Effect::Dither,
        },
        can_add: items.len() < profiles::MAX,
        items,
        ask: list.startup == "ask",
        selected,
        shown: selected,
        first: 0,
        hover: None,
        tracking: false,
        focus: None,
        dissolve: None,
        mix: Vec::new(),
        surface: gfx::Surface::default(),
        brushes: Brushes::default(),
        title: font(NAME_FONT, 44.0, semi, left)?,
        text: font(TEXT_FONT, 14.0, normal, left)?,
        center: font(TEXT_FONT, 13.0, normal, center)?,
        strong: font(TEXT_FONT, 14.0, semi, center)?,
        initial: font(NAME_FONT, 28.0, semi, center)?,
        icons: font(ICON_FONT, 12.0, normal, center)?,
    };
    picker.reveal();
    let window_title = HSTRING::from(picker.window_title());
    let mut slot = Some(Box::new(RefCell::new(picker)));
    // On success WM_NCCREATE takes the box (freed in WM_NCDESTROY).
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            &window_title,
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            Some((&raw mut slot).cast()),
        )?
    };
    WINDOW.store(hwnd.0 as isize, Ordering::Relaxed);
    unsafe {
        // Centered on the monitor the cursor is on, sized for that monitor's DPI.
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST), &mut info);
        let area = info.rcWork;
        gfx::place_in_work_area(hwnd, area, WIDTH, HEIGHT, |w, h, _| {
            (area.left + (area.right - area.left - w) / 2, area.top + (area.bottom - area.top - h) / 2)
        });
        gfx::round_corners(hwnd);
        with_picker(hwnd, |p| p.load(hwnd));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = UpdateWindow(hwnd);
    }
    Ok(())
}

/// The pictures of a profile for a client area of `width` × `height` pixels at `scale`.
fn pictures(root: &Path, profile: &profiles::Profile, effect: Effect, width: u32, height: u32, scale: f32) -> Pictures {
    let side = (PHOTO * scale).round().max(1.0) as u32;
    let photo = profiles::photo(root, &profile.id, side);
    let (bw, bh) = BLUR_SIZE;
    let small = profiles::banner(root, profile, bw, bh);
    let (banner, small) = match small.ramp {
        Some(ramp) if effect == Effect::Dither => {
            let cell = (CELL * scale).round().max(1.0) as usize;
            let (w, h) = (width as usize, height as usize);
            let (gw, gh) = (w.div_ceil(cell), h.div_ceil(cell));
            let picture = profiles::banner(root, profile, gw as u32, gh as u32);
            let grid = artwork::dither(&picture.pixels, gw, &picture.ramp.unwrap_or(ramp));
            let mut out = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                let row = y / cell * gw;
                for x in 0..w {
                    let at = (row + x / cell) * 4;
                    out.extend_from_slice(&grid[at..at + 4]);
                }
            }
            (out, artwork::dither(&small.pixels, bw as usize, &ramp))
        }
        _ => (profiles::banner(root, profile, width, height).pixels, small.pixels),
    };
    Pictures { banner, width, height, blur: artwork::soften(&small, bw as usize, 3), photo, side }
}

/// `to` over `from`, by the dither's thresholds in blocks of `block` pixels: the share `t` of them is `to`.
fn mix(from: &[u8], to: &[u8], width: usize, block: usize, t: f32, out: &mut Vec<u8>) {
    out.clear();
    for (y, row) in to.chunks(width * 4).enumerate() {
        for (x, span) in row.chunks(block * 4).enumerate() {
            let at = y * width * 4 + x * block * 4;
            let old = artwork::bayer(x & 7, (y / block) & 7) > t;
            out.extend_from_slice(if old { &from[at..at + span.len()] } else { span });
        }
    }
}

fn bitmap(c: &gfx::Canvas, width: u32, height: u32, pixels: &[u8]) -> Option<ID2D1Bitmap> {
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    let size = D2D_SIZE_U { width, height };
    unsafe { c.target.CreateBitmap(size, Some(pixels.as_ptr() as _), width * 4, &props).ok() }
}

pub fn bitmap_brush(c: &gfx::Canvas, width: u32, height: u32, pixels: &[u8]) -> Option<ID2D1BitmapBrush> {
    let bitmap = bitmap(c, width, height, pixels)?;
    unsafe { c.target.CreateBitmapBrush(&bitmap, None, None).ok() }
}

fn rounded(r: D2D_RECT_F, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }
}

fn grow(r: D2D_RECT_F, by: f32) -> D2D_RECT_F {
    rect(r.left - by, r.top - by, r.right + by, r.bottom + by)
}

fn plate_rect(slot: usize) -> D2D_RECT_F {
    let left = PLATES_LEFT + slot as f32 * PLATE_STEP;
    rect(left, PLATES_TOP, left + PLATE_W, PLATES_TOP + PLATE_H)
}

impl Picker {
    fn plates(&self) -> usize {
        self.items.len() + usize::from(self.can_add)
    }

    fn window_title(&self) -> String {
        let name = match self.items.get(self.selected) {
            Some(item) => format!("{}, {}", item.name, item.detail),
            None => t("New profile").into(),
        };
        format!("{name} - feathertune")
    }

    /// Scrolls the selected plate onto the shelf.
    fn reveal(&mut self) {
        self.first = self.first.clamp((self.selected + 1).saturating_sub(FIT), self.selected);
    }

    /// Makes every profile's pictures for the window's size, the shown one first.
    fn load(&mut self, hwnd: HWND) {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut client);
        }
        let (width, height) = (client.right.max(1) as u32, client.bottom.max(1) as u32);
        let scale = gfx::scale(hwnd);
        let load = LOAD.fetch_add(1, Ordering::Relaxed) + 1;
        let (root, profiles, effect, first) = (self.root.clone(), self.list.profiles.clone(), self.effect, self.shown);
        std::thread::spawn(move || {
            let order = std::iter::once(first).chain((0..profiles.len()).filter(|i| *i != first));
            for i in order {
                let made = pictures(&root, &profiles[i], effect, width, height, scale);
                if LOAD.load(Ordering::Relaxed) != load {
                    return;
                }
                LOADED.lock().unwrap().push((load, i, made));
                let hwnd = WINDOW.load(Ordering::Relaxed);
                unsafe {
                    let _ = PostMessageW(Some(HWND(hwnd as _)), WM_LOADED, WPARAM(0), LPARAM(0));
                }
            }
        });
    }

    fn take_loaded(&mut self) {
        let load = LOAD.load(Ordering::Relaxed);
        for (of, i, pictures) in LOADED.lock().unwrap().drain(..) {
            if of == load
                && let Some(item) = self.items.get_mut(i)
            {
                (item.banner, item.blur, item.photo) = (None, None, None);
                item.pictures = Some(pictures);
            }
        }
        // The sizes may be new.
        self.brushes.mix = None;
        self.dissolve = None;
    }

    fn hit(&self, x: f32, y: f32) -> Option<Target> {
        let inside = |r: D2D_RECT_F| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y);
        for (target, r) in [(Target::Close, CLOSE), (Target::Ask, ASK), (Target::Open, OPEN)] {
            if inside(r) {
                return Some(target);
            }
        }
        (0..FIT)
            .find(|s| self.first + s < self.plates() && inside(plate_rect(*s)))
            .map(|s| Target::Plate(self.first + s))
    }

    fn select(&mut self, hwnd: HWND, plate: usize) {
        let plate = plate.min(self.plates() - 1);
        if plate == self.selected {
            return;
        }
        self.selected = plate;
        self.reveal();
        if plate < self.items.len() && plate != self.shown {
            let ready = |i: usize| self.items[i].pictures.is_some();
            let moves = self.effect != Effect::Plain && ready(self.shown) && ready(plate);
            self.dissolve = moves.then(|| (self.shown, Instant::now()));
            self.shown = plate;
            if moves {
                unsafe {
                    SetTimer(Some(hwnd), TIMER, FRAME_MS, None);
                }
            }
        }
        unsafe {
            let _ = SetWindowTextW(hwnd, &HSTRING::from(self.window_title()));
        }
        gfx::invalidate(hwnd);
    }

    /// Ends the picker with the selected plate. The caller destroys the window after the borrow.
    fn answer(&self) {
        let id = self.items.get(self.selected).map(|i| i.id.clone());
        *ANSWER.lock().unwrap() = Some(Answer { id, ask: self.ask });
    }

    /// A key; whether it answered.
    fn key(&mut self, hwnd: HWND, key: u16) -> bool {
        let focus = self.focus.unwrap_or(Focus::Plates);
        let step = |by: isize| {
            let n = self.plates() as isize;
            (self.selected as isize + by).clamp(0, n - 1) as usize
        };
        match key {
            k if k == VK_LEFT.0 || k == VK_RIGHT.0 || k == VK_HOME.0 || k == VK_END.0 => {
                let to = match k {
                    k if k == VK_LEFT.0 => step(-1),
                    k if k == VK_RIGHT.0 => step(1),
                    k if k == VK_HOME.0 => 0,
                    _ => self.plates() - 1,
                };
                self.focus = Some(Focus::Plates);
                self.select(hwnd, to);
            }
            k if k == VK_TAB.0 => {
                let order = [Focus::Plates, Focus::Ask, Focus::Open];
                let at = order.iter().position(|f| *f == focus).unwrap_or(0);
                let back = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
                // The first Tab shows where the keyboard is.
                let to = if self.focus.is_none() { 0 } else { (at + if back { 2 } else { 1 }) % 3 };
                self.focus = Some(order[to]);
            }
            k if (k == VK_SPACE.0 || k == VK_RETURN.0) && focus == Focus::Ask => self.ask = !self.ask,
            k if k == VK_SPACE.0 || k == VK_RETURN.0 => {
                self.answer();
                return true;
            }
            _ => return false,
        }
        gfx::invalidate(hwnd);
        false
    }

    fn set_hover(&mut self, hwnd: HWND, hover: Option<Target>) {
        if hover.is_some() && !self.tracking {
            self.tracking = gfx::track_mouse_leave(hwnd, false);
        }
        if self.hover != hover {
            self.hover = hover;
            gfx::invalidate(hwnd);
        }
    }

    /// How far the dissolve is, ending it when it is done.
    fn progress(&mut self) -> Option<(usize, f32)> {
        let (from, start) = self.dissolve?;
        let t = start.elapsed().as_secs_f32() / DISSOLVE.as_secs_f32();
        if t >= 1.0 {
            self.dissolve = None;
            return None;
        }
        Some((from, t))
    }

    fn paint(&mut self, hwnd: HWND) {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut client);
        }
        let progress = self.progress();
        let block = ((CELL * gfx::scale(hwnd)).round().max(1.0) as usize) * 4;
        let plates = self.plates();
        let (shown, selected, first, hover, focus) = (self.shown, self.selected, self.first, self.hover, self.focus);
        let (effect, ask) = (self.effect, self.ask);
        let Picker { surface, items, brushes, mix: mixed, title, text, center, strong, initial, icons, .. } = self;
        surface.paint(hwnd, client, |c| {
            if brushes.generation != c.generation {
                *brushes = Brushes { generation: c.generation, ..Brushes::default() };
                for item in items.iter_mut() {
                    (item.banner, item.blur, item.photo) = (None, None, None);
                }
            }
            let white = gfx::rgb(0xffffff);
            let light = gfx::rgb(TEXT);
            let all = rect(0.0, 0.0, WIDTH, HEIGHT);
            c.fill(all, gfx::rgb(INK));
            for item in items.iter_mut() {
                let Some(p) = &item.pictures else { continue };
                if item.blur.is_none() {
                    item.blur = bitmap_brush(c, BLUR_SIZE.0, BLUR_SIZE.1, &p.blur);
                }
                if item.photo.is_none()
                    && let Some(photo) = &p.photo
                {
                    item.photo = bitmap_brush(c, p.side, p.side, photo);
                }
            }
            for i in [Some(shown), progress.map(|(from, _)| from)].into_iter().flatten() {
                let item = &mut items[i];
                if let (None, Some(p)) = (&item.banner, &item.pictures) {
                    item.banner = bitmap(c, p.width, p.height, &p.banner);
                }
            }

            // The banner, exactly on the window's pixels.
            let draw = |b: &ID2D1Bitmap, opacity: f32| unsafe {
                let mode = D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
                let scale = gfx::scale(hwnd);
                let size = b.GetPixelSize();
                let r = rect(0.0, 0.0, size.width as f32 / scale, size.height as f32 / scale);
                c.target.DrawBitmap(b, Some(&r), opacity, mode, None);
            };
            let item = &items[shown];
            match (progress, &item.banner, &item.pictures) {
                (Some((from, t)), Some(to), Some(p)) if effect == Effect::Dither => {
                    if let Some(old) = items[from].pictures.as_ref().filter(|o| o.banner.len() == p.banner.len()) {
                        mix(&old.banner, &p.banner, p.width as usize, block, t, mixed);
                        if brushes.mix.is_none() {
                            brushes.mix = bitmap(c, p.width, p.height, mixed);
                        }
                        if let Some(b) = &brushes.mix {
                            unsafe {
                                let _ = b.CopyFromMemory(None, mixed.as_ptr().cast(), p.width * 4);
                            }
                            draw(b, 1.0);
                        }
                    } else {
                        draw(to, 1.0);
                    }
                }
                (Some((from, t)), Some(to), _) => {
                    if let Some(old) = &items[from].banner {
                        draw(old, 1.0);
                    }
                    draw(to, t);
                }
                (None, Some(b), _) => draw(b, 1.0),
                _ => {}
            }

            // Shade under the name: banners can be bright there.
            if brushes.shade.is_none() {
                let (dark, clear) = (gfx::rgba(0x0a0818, 0.88), gfx::rgba(0x0a0818, 0.0));
                brushes.shade = c.linear(point(0.0, HEIGHT * 0.3), point(0.0, HEIGHT), clear, dark);
                brushes.glow = c.radial(gfx::rgba(0x0a0818, 0.8));
                brushes.edge = c.solid(gfx::rgba(0xffffff, 0.16));
                brushes.ring = c.solid(white);
            }
            if let Some(shade) = &brushes.shade {
                c.fill_with(all, shade);
            }
            if let Some(glow) = &brushes.glow {
                unsafe {
                    glow.SetCenter(point(150.0, 238.0));
                    glow.SetRadiusX(430.0);
                    glow.SetRadiusY(130.0);
                }
                c.fill_with(all, glow);
            }
            let (name, detail) = match items.get(selected) {
                Some(item) => (item.name.as_str(), item.detail.as_str()),
                None => (t("New profile"), t("Starts empty: its own account, settings and plugins")),
            };
            c.text(name, title, rect(32.0, 188.0, WIDTH - 32.0, 246.0), white);
            c.text(detail, text, rect(34.0, 244.0, WIDTH - 32.0, 268.0), gfx::with_alpha(white, 0.88));

            // The shelf: the blurred banner, then a dark tint and a thin edge.
            let plate = rounded(SHELF, SHELF_RADIUS);
            let frost = |i: usize, opacity: f32| {
                if let Some(blur) = &items[i].blur {
                    gfx::cover_brush(blur, BLUR_SIZE.0, BLUR_SIZE.1, all);
                    unsafe {
                        blur.SetOpacity(opacity);
                        c.target.FillRoundedRectangle(&plate, blur);
                    }
                }
            };
            if effect == Effect::Plain {
                c.pill(SHELF, SHELF_RADIUS, gfx::rgba(0x15122a, 0.94));
            } else {
                match progress {
                    Some((from, t)) => {
                        frost(from, 1.0);
                        frost(shown, t);
                    }
                    None => frost(shown, 1.0),
                }
                c.pill(SHELF, SHELF_RADIUS, gfx::rgba(0x100c22, 0.6));
            }
            if let Some(edge) = &brushes.edge {
                unsafe { c.target.DrawRoundedRectangle(&rounded(grow(SHELF, -0.5), SHELF_RADIUS), edge, 1.0, None) };
            }
            let ring = |r: D2D_RECT_F, radius: f32, width: f32| {
                if let Some(brush) = &brushes.ring {
                    unsafe { c.target.DrawRoundedRectangle(&rounded(r, radius), brush, width, None) };
                }
            };

            for slot in 0..FIT.min(plates - first) {
                let i = first + slot;
                let r = plate_rect(slot);
                if i == selected {
                    c.pill(r, 10.0, gfx::rgba(0xffffff, 0.15));
                } else if hover == Some(Target::Plate(i)) {
                    c.pill(r, 10.0, gfx::rgba(0xffffff, 0.08));
                }
                let left = r.left + (PLATE_W - PHOTO) / 2.0;
                let photo = rect(left, r.top + 12.0, left + PHOTO, r.top + 12.0 + PHOTO);
                match items.get(i) {
                    Some(item) => {
                        match (&item.photo, item.pictures.as_ref()) {
                            (Some(brush), Some(p)) => {
                                gfx::cover_brush(brush, p.side, p.side, photo);
                                unsafe { c.target.FillRoundedRectangle(&rounded(photo, PHOTO_RADIUS), brush) };
                            }
                            _ => {
                                c.pill(photo, PHOTO_RADIUS, gfx::rgb(item.color));
                                let letter: String = item.name.chars().take(1).flat_map(char::to_uppercase).collect();
                                c.text(&letter, initial, photo, white);
                            }
                        }
                        if i == selected {
                            ring(grow(photo, 3.0), PHOTO_RADIUS + 3.0, 2.0);
                        }
                    }
                    None => {
                        c.pill(photo, PHOTO_RADIUS, gfx::rgba(0xffffff, 0.12));
                        c.text("\u{e710}", icons, photo, white);
                        if i == selected {
                            ring(grow(photo, 3.0), PHOTO_RADIUS + 3.0, 2.0);
                        }
                    }
                }
                let label = items.get(i).map_or_else(|| t("New profile"), |item| item.name.as_str());
                c.text(label, center, rect(r.left + 4.0, photo.bottom + 8.0, r.right - 4.0, r.bottom - 4.0), light);
                if i == selected && focus == Some(Focus::Plates) {
                    ring(grow(r, -1.0), 10.0, 1.0);
                }
            }
            // More plates to either side.
            let arrow = |glyph: &str, x: f32| {
                c.text(glyph, icons, rect(x, PLATES_TOP, x + 16.0, PLATES_TOP + PLATE_H), gfx::with_alpha(white, 0.8));
            };
            if first > 0 {
                arrow("\u{e76b}", SHELF.left + 3.0);
            }
            if first + FIT < plates {
                arrow("\u{e76c}", SHELF.right - 19.0);
            }

            let mid = (ASK.top + ASK.bottom) / 2.0;
            let check = rect(ASK.left + 4.0, mid - 9.0, ASK.left + 22.0, mid + 9.0);
            if ask {
                c.pill(check, 4.0, light);
                c.text("\u{e73e}", icons, check, gfx::rgb(INK));
            } else {
                let alpha = if hover == Some(Target::Ask) { 0.22 } else { 0.14 };
                c.pill(check, 4.0, gfx::rgba(0xffffff, alpha));
            }
            let label = rect(check.right + 10.0, ASK.top, ASK.right, ASK.bottom);
            c.text(t("Always ask when opening"), text, label, gfx::with_alpha(light, 0.9));
            if focus == Some(Focus::Ask) {
                ring(grow(check, 3.0), 6.0, 1.0);
            }
            c.pill(OPEN, 8.0, gfx::with_alpha(light, if hover == Some(Target::Open) { 1.0 } else { 0.92 }));
            c.text(if selected < items.len() { t("Open") } else { t("Create") }, strong, OPEN, gfx::rgb(0x17122e));
            if focus == Some(Focus::Open) {
                ring(grow(OPEN, 3.0), 10.0, 1.0);
            }
            if hover == Some(Target::Close) {
                c.fill(CLOSE, gfx::rgb(0xc42b1c));
            } else {
                c.fill(CLOSE, gfx::rgba(0x0a0818, 0.35));
            }
            c.text("\u{e8bb}", icons, CLOSE, white);
        });
    }
}

type Cell = RefCell<Picker>;

fn with_picker<R>(hwnd: HWND, f: impl FnOnce(&mut Picker) -> R) -> Option<R> {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Cell;
    if ptr.is_null() {
        return None;
    }
    let mut guard = unsafe { &*ptr }.try_borrow_mut().ok()?;
    Some(f(&mut guard))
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
        match msg {
            // Everything that is not a control drags the window.
            WM_NCHITTEST => {
                let (x, y) = gfx::screen_dip(hwnd, lparam);
                let control = with_picker(hwnd, |p| p.hit(x, y)).flatten().is_some();
                return LRESULT(if control { HTCLIENT } else { HTCAPTION } as isize);
            }
            WM_MOUSEMOVE => {
                let (x, y) = gfx::client_dip(hwnd, lparam);
                with_picker(hwnd, |p| {
                    let hover = p.hit(x, y);
                    p.set_hover(hwnd, hover);
                });
                return LRESULT(0);
            }
            WM_NCMOUSEMOVE => {
                with_picker(hwnd, |p| p.set_hover(hwnd, None));
            }
            m if m == WM_MOUSELEAVE => {
                with_picker(hwnd, |p| {
                    p.tracking = false;
                    p.set_hover(hwnd, None);
                });
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let up = (wparam.0 >> 16) as i16 > 0;
                with_picker(hwnd, |p| {
                    let last = p.plates().saturating_sub(FIT);
                    p.first = if up { p.first.saturating_sub(1) } else { (p.first + 1).min(last) };
                    gfx::invalidate(hwnd);
                });
                return LRESULT(0);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let (x, y) = gfx::client_dip(hwnd, lparam);
                let done = with_picker(hwnd, |p| {
                    p.focus = None;
                    match p.hit(x, y) {
                        Some(Target::Close) => return true,
                        Some(Target::Ask) => p.ask = !p.ask,
                        Some(Target::Open) => {
                            p.answer();
                            return true;
                        }
                        Some(Target::Plate(i)) => {
                            let again = msg == WM_LBUTTONDBLCLK && i == p.selected;
                            p.select(hwnd, i);
                            if again {
                                p.answer();
                                return true;
                            }
                        }
                        None => {}
                    }
                    gfx::invalidate(hwnd);
                    false
                });
                if done == Some(true) {
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let key = wparam.0 as u16;
                if key == VK_ESCAPE.0 || with_picker(hwnd, |p| p.key(hwnd, key)) == Some(true) {
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }
            // Closed without an answer: the app does not start.
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            WM_PAINT => {
                with_picker(hwnd, |p| p.paint(hwnd));
                return LRESULT(0);
            }
            WM_LOADED => {
                with_picker(hwnd, Picker::take_loaded);
                gfx::invalidate(hwnd);
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER => {
                if with_picker(hwnd, |p| p.progress().is_none()) == Some(true) {
                    let _ = KillTimer(Some(hwnd), TIMER);
                }
                gfx::invalidate(hwnd);
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let r = &*(lparam.0 as *const RECT);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let _ = SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                with_picker(hwnd, |p| p.load(hwnd));
                gfx::invalidate(hwnd);
                return LRESULT(0);
            }
            WM_DESTROY => {
                let _ = KillTimer(Some(hwnd), TIMER);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dissolve_goes_from_one_picture_to_the_other() {
        let (w, h) = (64usize, 40usize);
        let (from, to) = (vec![0u8; w * h * 4], vec![255u8; w * h * 4]);
        let mut out = Vec::new();
        let share = |out: &[u8]| out.iter().filter(|b| **b == 255).count() as f32 / out.len() as f32;
        mix(&from, &to, w, 4, 0.0, &mut out);
        assert_eq!(out, from);
        mix(&from, &to, w, 4, 1.0, &mut out);
        assert_eq!(out, to);
        mix(&from, &to, w, 4, 0.5, &mut out);
        assert_eq!(out.len(), to.len());
        assert!((share(&out) - 0.5).abs() < 0.1);
    }
}
