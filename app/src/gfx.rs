//! Direct2D/DirectWrite drawing shared by the native title bar (titlebar.rs) and the mini player
//! (miniplayer.rs), plus their colors: system light/dark and the album theme (`Theme`, set by
//! album_color.rs, with a short fade between two themes).
//!
//! Each window paints in WM_PAINT through a DC render target bound to the paint HDC, so the drawing
//! is clipped like GDI (the title bar never draws over the child webview below it). Everything is in
//! DIPs: the target gets the window's DPI. Icons are glyphs of "Segoe MDL2 Assets" (Windows 10 and 11).
//! Both windows live on the main thread, so the factories are per thread.
//!
//! `Offscreen` is the same drawing into a 32-bit bitmap with alpha, for what Windows takes as pixels:
//! the floating lyrics (a layered window), the taskbar's thumbnail button icons and the lyrics cards.

use std::cell::OnceCell;
use std::mem::ManuallyDrop;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, E_INVALIDARG, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U, D2D1_ALPHA_MODE, D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED,
    D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_1_0,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1BitmapBrush, ID2D1BitmapRenderTarget, ID2D1Brush,
    ID2D1DCRenderTarget, ID2D1Factory, ID2D1LinearGradientBrush, ID2D1RadialGradientBrush, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory,
    IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, EndPaint, GdiFlush, HBITMAP, HDC, HGDIOBJ, InvalidateRect, PAINTSTRUCT, ScreenToClient, SelectObject,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};
use windows::core::{Error, HSTRING, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

pub const ICON_FONT: &str = "Segoe MDL2 Assets";
pub const TEXT_FONT: &str = "Segoe UI";
/// In the `Win32_UI_Controls` feature of `windows`, too big to enable for one constant.
pub const WM_MOUSELEAVE: u32 = 0x02a3;

#[derive(Clone)]
struct Factories {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
}

thread_local! {
    /// Never released: Direct2D faults when its factory goes away while the process is ending.
    static FACTORIES: OnceCell<ManuallyDrop<Factories>> = const { OnceCell::new() };
}

fn factories() -> Result<Factories> {
    FACTORIES.with(|cell| {
        if let Some(f) = cell.get() {
            return Ok((**f).clone());
        }
        let f = unsafe {
            Factories {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                dwrite: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
            }
        };
        Ok((**cell.get_or_init(|| ManuallyDrop::new(f))).clone())
    })
}

/// A single-line text format, vertically centered, cut with an ellipsis.
pub fn text_format(
    family: &str,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
) -> Result<IDWriteTextFormat> {
    let dwrite = factories()?.dwrite;
    unsafe {
        let format = dwrite.CreateTextFormat(
            &HSTRING::from(family),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("en-us"),
        )?;
        format.SetTextAlignment(align)?;
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let ellipsis = dwrite.CreateEllipsisTrimmingSign(&format)?;
        let trimming =
            DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        format.SetTrimming(&trimming, &ellipsis)?;
        Ok(format)
    }
}

/// A text layout of `text` in a box of `width` × `height` DIPs, for styling ranges of it.
pub fn text_layout(text: &str, format: &IDWriteTextFormat, width: f32, height: f32) -> Result<IDWriteTextLayout> {
    let text: Vec<u16> = text.encode_utf16().collect();
    unsafe { factories()?.dwrite.CreateTextLayout(&text, format, width, height) }
}

pub const fn point(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

pub const fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F { left, top, right, bottom }
}

pub const fn rgb(hex: u32) -> D2D1_COLOR_F {
    rgba(hex, 1.0)
}

pub const fn rgba(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a,
    }
}

pub fn with_alpha(c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a: c.a * a, ..c }
}

/// The window's scale factor (1.0 at 96 DPI).
pub fn scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

pub fn invalidate(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Signed client mouse coordinates in DIPs from `WM_*MOUSE*` `lparam`.
pub fn client_dip(hwnd: HWND, lparam: LPARAM) -> (f32, f32) {
    let s = scale(hwnd);
    let (x, y) = (i32::from(lparam.0 as i16), i32::from((lparam.0 >> 16) as i16));
    (x as f32 / s, y as f32 / s)
}

/// Screen coordinates from `WM_NCHITTEST` `lparam` converted to client DIPs.
pub fn screen_dip(hwnd: HWND, lparam: LPARAM) -> (f32, f32) {
    let mut p = POINT { x: i32::from(lparam.0 as i16), y: i32::from((lparam.0 >> 16) as i16) };
    unsafe {
        let _ = ScreenToClient(hwnd, &mut p);
    }
    let s = scale(hwnd);
    (p.x as f32 / s, p.y as f32 / s)
}

pub fn track_mouse_leave(hwnd: HWND, nonclient: bool) -> bool {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: if nonclient { TME_LEAVE | TME_NONCLIENT } else { TME_LEAVE },
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    unsafe { TrackMouseEvent(&mut tme) }.is_ok()
}

pub fn round_corners(hwnd: HWND) {
    let corner = DWMWCP_ROUND;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast(),
            size_of_val(&corner) as u32,
        );
    }
}

/// Moves a bitmap brush of `width` × `height` so the center-cropped image covers `r`.
pub fn cover_brush(brush: &ID2D1BitmapBrush, width: u32, height: u32, r: D2D_RECT_F) {
    let (w, h) = (width as f32, height as f32);
    let k = ((r.right - r.left) / w).max((r.bottom - r.top) / h);
    let x = r.left + ((r.right - r.left) - w * k) / 2.0;
    let y = r.top + ((r.bottom - r.top) - h * k) / 2.0;
    unsafe { brush.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x, M32: y }) };
}

/// Places a DIP-sized popup window inside `work`: moves 1×1 onto the target monitor first so `scale(hwnd)`
/// reads that monitor's DPI, asks `desired(w, h, scale)` for `(x, y)`, and clamps inside `work`.
pub fn place_in_work_area(
    hwnd: HWND,
    work: RECT,
    width_dip: f32,
    height_dip: f32,
    desired: impl FnOnce(i32, i32, f32) -> (i32, i32),
) {
    unsafe {
        let _ = SetWindowPos(hwnd, None, work.left, work.top, 1, 1, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    let s = scale(hwnd);
    let (w, h) = ((width_dip * s).round() as i32, (height_dip * s).round() as i32);
    let (x, y) = desired(w, h, s);
    let x = x.clamp(work.left, (work.right - w).max(work.left));
    let y = y.clamp(work.top, (work.bottom - h).max(work.top));
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// Colors of our own surfaces.
#[derive(Clone, Copy)]
pub struct Palette {
    pub background: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    /// Button hover and other soft fills.
    pub hover: D2D1_COLOR_F,
    /// The "app mode" of Windows, whatever the theme.
    pub system_dark: bool,
}

/// The colors of the "ink in water" look, taken from the artwork: a deep ink and the four glows (the
/// first is the dominant color). The ink is always dark, so the white text on it is readable.
#[derive(Clone, Copy, PartialEq)]
pub struct Theme {
    pub ink: u32,
    pub glows: [u32; 4],
}

/// How long the colors take to flow from one theme to the next.
const FADE: Duration = Duration::from_millis(700);

struct Fade {
    from: Option<Theme>,
    to: Option<Theme>,
    /// `None`: settled on `to`.
    start: Option<Instant>,
}

static THEME: Mutex<Fade> = Mutex::new(Fade { from: None, to: None, start: None });

/// The theme being shown and the one it flows from (`None`: the default look), with the progress `t`
/// (0..1, eased) of the flow.
pub struct Blend {
    pub from: Option<Theme>,
    pub to: Option<Theme>,
    pub t: f32,
}

pub fn blend() -> Blend {
    let mut f = THEME.lock().unwrap();
    if f.start.is_some_and(|s| s.elapsed() >= FADE) {
        f.from = f.to;
        f.start = None;
    }
    let t = f.start.map_or(1.0, |s| (s.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0));
    Blend { from: f.from, to: f.to, t: t * t * (3.0 - 2.0 * t) }
}

/// Whether the colors are still flowing (the callers' frame timers run only then).
pub fn fading() -> bool {
    THEME.lock().unwrap().start.is_some_and(|s| s.elapsed() < FADE)
}

/// Sets or clears (`None`: the default look) the album theme. The new colors flow in; clearing is
/// instant. The caller repaints the title bar and the mini player.
pub fn set_theme(theme: Option<Theme>) {
    let mut f = THEME.lock().unwrap();
    if f.to == theme {
        return;
    }
    f.from = f.to;
    f.to = theme;
    f.start = theme.is_some().then(Instant::now);
}

pub fn lerp_color(a: u32, b: u32, t: f32) -> u32 {
    let ch = |shift: u32| {
        let (x, y) = (((a >> shift) & 0xff) as f32, ((b >> shift) & 0xff) as f32);
        (x + (y - x) * t).round() as u32
    };
    ch(16) << 16 | ch(8) << 8 | ch(0)
}

pub fn palette() -> Palette {
    let system_dark = dark_mode();
    let b = blend();
    let base = if system_dark { 0x202020 } else { 0xf3f3f3 };
    let (background, dark) = match b.to {
        Some(to) => (rgb(lerp_color(b.from.map_or(base, |f| f.ink), to.ink, b.t)), luminance(to.ink) < 0.5),
        None => (rgb(base), system_dark),
    };
    let text = if dark { rgb(0xffffff) } else { rgb(0x000000) };
    Palette { background, text, hover: with_alpha(text, 0.08), system_dark }
}

/// Relative luminance of an sRGB color, 0..1 (WCAG).
pub fn luminance(c: u32) -> f32 {
    let channel = |shift: u32| {
        let v = ((c >> shift) & 0xff) as f32 / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

static DARK_MODE: OnceLock<AtomicBool> = OnceLock::new();

fn read_dark_mode() -> bool {
    let mut value = 1u32;
    let mut size = 4u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    result.is_ok() && value == 0
}

/// The "app mode" of Settings > Personalization > Colors (cached; refreshed on `WM_SETTINGCHANGE`).
pub fn dark_mode() -> bool {
    DARK_MODE.get_or_init(|| AtomicBool::new(read_dark_mode())).load(Ordering::Relaxed)
}

/// Refreshes the cached "app mode" from Windows.
pub fn refresh_dark_mode() -> bool {
    let dark = read_dark_mode();
    match DARK_MODE.get() {
        Some(cached) => cached.store(dark, Ordering::Relaxed),
        None => {
            let _ = DARK_MODE.set(AtomicBool::new(dark));
        }
    }
    dark
}

/// A window's Direct2D target, kept between paints and rebuilt when the device is lost.
#[derive(Default)]
pub struct Surface {
    target: Option<(ID2D1DCRenderTarget, ID2D1SolidColorBrush)>,
    /// Bumped whenever the target is rebuilt, so callers know to rebuild their bitmaps.
    pub generation: u32,
}

pub struct Canvas<'a> {
    pub target: &'a ID2D1DCRenderTarget,
    brush: &'a ID2D1SolidColorBrush,
    /// `Surface::generation`: brushes made on an older target must be rebuilt.
    pub generation: u32,
}

impl Canvas<'_> {
    pub fn fill(&self, r: D2D_RECT_F, color: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&color);
            self.target.FillRectangle(&r, self.brush);
        }
    }

    pub fn pill(&self, r: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
        let rounded = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
        unsafe {
            self.brush.SetColor(&color);
            self.target.FillRoundedRectangle(&rounded, self.brush);
        }
    }

    /// A soft round glow brush: `color` at the center fading out at radius 1. Callers keep it between
    /// frames and move it with SetCenter/SetRadiusX/SetRadiusY/SetOpacity.
    pub fn radial(&self, color: D2D1_COLOR_F) -> Option<ID2D1RadialGradientBrush> {
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color },
            D2D1_GRADIENT_STOP { position: 0.45, color: with_alpha(color, 0.55) },
            D2D1_GRADIENT_STOP { position: 1.0, color: with_alpha(color, 0.0) },
        ];
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: point(0.0, 0.0),
            gradientOriginOffset: point(0.0, 0.0),
            radiusX: 1.0,
            radiusY: 1.0,
        };
        unsafe {
            let stops =
                self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_1_0, D2D1_EXTEND_MODE_CLAMP).ok()?;
            self.target.CreateRadialGradientBrush(&props, None, &stops).ok()
        }
    }

    /// A gradient brush from `a` at `from` to `b` at `to`.
    pub fn linear(
        &self,
        from: Vector2,
        to: Vector2,
        a: D2D1_COLOR_F,
        b: D2D1_COLOR_F,
    ) -> Option<ID2D1LinearGradientBrush> {
        let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: a }, D2D1_GRADIENT_STOP { position: 1.0, color: b }];
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: from, endPoint: to };
        unsafe {
            let stops =
                self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_1_0, D2D1_EXTEND_MODE_CLAMP).ok()?;
            self.target.CreateLinearGradientBrush(&props, None, &stops).ok()
        }
    }

    pub fn solid(&self, color: D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.target.CreateSolidColorBrush(&color, None).ok() }
    }

    pub fn fill_with<B: windows_core::Param<ID2D1Brush>>(&self, r: D2D_RECT_F, brush: B) {
        unsafe { self.target.FillRectangle(&r, brush) }
    }

    /// A text layout drawn at `origin`; ranges without their own brush use `color`.
    pub fn layout(&self, layout: &IDWriteTextLayout, origin: Vector2, color: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&color);
            self.target.DrawTextLayout(origin, layout, self.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }

    pub fn text(&self, text: &str, format: &IDWriteTextFormat, r: D2D_RECT_F, color: D2D1_COLOR_F) {
        let mut stack = [0u16; 128];
        let mut heap = Vec::new();
        let slice: &[u16] = if text.len() <= stack.len() {
            let mut n = 0;
            for u in text.encode_utf16() {
                if n < stack.len() {
                    stack[n] = u;
                    n += 1;
                } else {
                    heap.clear();
                    heap.extend(text.encode_utf16());
                    break;
                }
            }
            if heap.is_empty() { &stack[..n] } else { &heap }
        } else {
            heap.extend(text.encode_utf16());
            &heap
        };
        unsafe {
            self.brush.SetColor(&color);
            self.target.DrawText(
                slice,
                format,
                &r,
                self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

/// Glow brushes per theme, kept between frames: a fade draws the old and the new theme's glows at
/// partial opacity instead of rebuilding brushes every frame. Rebuilt with the render target.
#[derive(Default)]
pub struct GlowSets {
    generation: u32,
    sets: Vec<(Theme, Vec<ID2D1RadialGradientBrush>)>,
}

impl GlowSets {
    /// Keeps a brush set for each of `themes` (built once) and drops the others.
    pub fn prepare(&mut self, c: &Canvas, themes: &[Theme]) {
        if self.generation != c.generation {
            self.sets.clear();
            self.generation = c.generation;
        }
        self.sets.retain(|(t, _)| themes.contains(t));
        for theme in themes {
            if self.sets.iter().any(|(t, _)| t == theme) {
                continue;
            }
            if let Some(set) = theme.glows.iter().map(|g| c.radial(rgb(*g))).collect::<Option<Vec<_>>>() {
                self.sets.push((*theme, set));
            }
        }
    }

    pub fn get(&self, theme: &Theme) -> Option<&[ID2D1RadialGradientBrush]> {
        self.sets.iter().find(|(t, _)| t == theme).map(|(_, set)| set.as_slice())
    }
}

/// Low-resolution compatible bitmap render target (128×16 px) for soft radial glows: shades ~60×
/// fewer pixels on the software DC target and bilinearly upscales onto the destination strip with
/// identical smoothness.
#[derive(Default)]
pub struct GlowStrip {
    generation: u32,
    rt: Option<ID2D1BitmapRenderTarget>,
    sets: Vec<(Theme, [ID2D1RadialGradientBrush; 4])>,
}

impl GlowStrip {
    const WIDTH: f32 = 128.0;
    const HEIGHT: f32 = 16.0;

    /// Renders `ink` plus normalized glows `(x, y, rx, ry, alpha)` for `layers` into the cached
    /// low-res surface and blits it bilinearly onto `dest`. Returns `false` if the compatible target
    /// is unavailable.
    pub fn draw(
        &mut self,
        c: &Canvas,
        dest: D2D_RECT_F,
        ink: D2D1_COLOR_F,
        layers: &[(Theme, f32)],
        glows: &[(f32, f32, f32, f32, f32); 4],
    ) -> bool {
        if self.generation != c.generation || self.rt.is_none() {
            self.sets.clear();
            self.generation = c.generation;
            let size = D2D_SIZE_F { width: Self::WIDTH, height: Self::HEIGHT };
            let px = D2D_SIZE_U { width: Self::WIDTH as u32, height: Self::HEIGHT as u32 };
            self.rt = unsafe {
                c.target
                    .CreateCompatibleRenderTarget(
                        Some(&size),
                        Some(&px),
                        None,
                        D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
                    )
                    .ok()
            };
        }
        let Some(rt) = &self.rt else { return false };
        self.sets.retain(|(t, _)| layers.iter().any(|(lt, _)| lt == t));
        for &(theme, _) in layers {
            if self.sets.iter().any(|(t, _)| *t == theme) {
                continue;
            }
            let make = |hex: u32| -> Option<ID2D1RadialGradientBrush> {
                let color = rgb(hex);
                let stops = [
                    D2D1_GRADIENT_STOP { position: 0.0, color },
                    D2D1_GRADIENT_STOP { position: 0.45, color: with_alpha(color, 0.55) },
                    D2D1_GRADIENT_STOP { position: 1.0, color: with_alpha(color, 0.0) },
                ];
                let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: point(0.0, 0.0),
                    gradientOriginOffset: point(0.0, 0.0),
                    radiusX: 1.0,
                    radiusY: 1.0,
                };
                unsafe {
                    let stops = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_1_0, D2D1_EXTEND_MODE_CLAMP).ok()?;
                    rt.CreateRadialGradientBrush(&props, None, &stops).ok()
                }
            };
            if let (Some(b0), Some(b1), Some(b2), Some(b3)) =
                (make(theme.glows[0]), make(theme.glows[1]), make(theme.glows[2]), make(theme.glows[3]))
            {
                self.sets.push((theme, [b0, b1, b2, b3]));
            }
        }
        let full = rect(0.0, 0.0, Self::WIDTH, Self::HEIGHT);
        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&ink));
            for &(theme, share) in layers {
                let Some((_, set)) = self.sets.iter().find(|(t, _)| *t == theme) else { continue };
                for (&(x, y, rx, ry, alpha), brush) in glows.iter().zip(set.iter()) {
                    brush.SetCenter(point(x * Self::WIDTH, y * Self::HEIGHT));
                    brush.SetRadiusX(rx * Self::WIDTH);
                    brush.SetRadiusY(ry * Self::HEIGHT);
                    brush.SetOpacity(alpha * share);
                    rt.FillRectangle(&full, brush);
                }
            }
            if rt.EndDraw(None, None).is_err() {
                self.rt = None;
                self.sets.clear();
                return false;
            }
            let Ok(bitmap) = rt.GetBitmap() else { return false };
            c.target.DrawBitmap(&bitmap, Some(&dest), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
        true
    }
}

impl Surface {
    /// Paints the window: validates the update region and draws `area` (client pixels) with `draw`,
    /// in DIPs from the top left of the client area.
    pub fn paint(&mut self, hwnd: HWND, area: RECT, draw: impl FnOnce(&Canvas)) {
        let mut ps = PAINTSTRUCT::default();
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        if area.right > area.left
            && area.bottom > area.top
            && let Err(e) = self.draw(hdc, hwnd, area, draw)
        {
            if e.code() == D2DERR_RECREATE_TARGET {
                self.target = None;
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            } else {
                eprintln!("paint failed: {e}");
            }
        }
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
    }

    fn draw(
        &mut self,
        hdc: windows::Win32::Graphics::Gdi::HDC,
        hwnd: HWND,
        area: RECT,
        draw: impl FnOnce(&Canvas),
    ) -> Result<()> {
        if self.target.is_none() {
            self.target = Some(dc_target(D2D1_ALPHA_MODE_IGNORE)?);
            self.generation = self.generation.wrapping_add(1);
        }
        let (target, brush) = self.target.as_ref().expect("just set");
        let dpi = scale(hwnd) * 96.0;
        unsafe {
            target.BindDC(hdc, &area)?;
            target.SetDpi(dpi, dpi);
            target.BeginDraw();
            draw(&Canvas { target, brush, generation: self.generation });
            target.EndDraw(None, None)
        }
    }
}

/// A DC render target and its one solid brush.
fn dc_target(alpha: D2D1_ALPHA_MODE) -> Result<(ID2D1DCRenderTarget, ID2D1SolidColorBrush)> {
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: alpha },
        dpiX: 0.0,
        dpiY: 0.0,
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
    };
    let target = unsafe { factories()?.d2d.CreateDCRenderTarget(&props)? };
    let brush = unsafe { target.CreateSolidColorBrush(&rgb(0), None)? };
    Ok((target, brush))
}

/// A top-down 32-bit premultiplied BGRA bitmap selected in a memory DC, drawn with Direct2D. Its size
/// is fixed; make a new one for another size. Main thread only (the factories are per thread).
pub struct Offscreen {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    pub width: i32,
    pub height: i32,
    target: Option<(ID2D1DCRenderTarget, ID2D1SolidColorBrush)>,
    /// Bumped whenever the target is rebuilt, as in `Surface`.
    pub generation: u32,
}

impl Offscreen {
    pub fn new(width: i32, height: i32) -> Result<Offscreen> {
        if width <= 0
            || height <= 0
            || (width as usize).checked_mul(height as usize).and_then(|n| n.checked_mul(4)).is_none()
        {
            return Err(Error::from(E_INVALIDARG));
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(Error::from_thread());
            }
            let mut bits = null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let old = SelectObject(dc, bitmap.into());
            Ok(Offscreen { dc, bitmap, old, bits: bits.cast(), width, height, target: None, generation: 0 })
        }
    }

    /// Clears the bitmap to transparent and draws it with `draw`, in DIPs at `scale`. Text is grayscale
    /// antialiased (ClearType needs an opaque background).
    pub fn draw(&mut self, scale: f32, mut draw: impl FnMut(&Canvas)) -> Result<()> {
        match self.draw_once(scale, &mut draw) {
            Err(e) if e.code() == D2DERR_RECREATE_TARGET => {
                self.target = None;
                self.draw_once(scale, &mut draw)
            }
            other => other,
        }
    }

    fn draw_once(&mut self, scale: f32, draw: &mut impl FnMut(&Canvas)) -> Result<()> {
        if self.target.is_none() {
            self.target = Some(dc_target(D2D1_ALPHA_MODE_PREMULTIPLIED)?);
            self.generation = self.generation.wrapping_add(1);
        }
        let (target, brush) = self.target.as_ref().expect("just set");
        let area = RECT { left: 0, top: 0, right: self.width, bottom: self.height };
        let result = unsafe {
            target.BindDC(self.dc, &area)?;
            target.SetDpi(scale * 96.0, scale * 96.0);
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.BeginDraw();
            target.Clear(Some(&rgba(0, 0.0)));
            draw(&Canvas { target, brush, generation: self.generation });
            let result = target.EndDraw(None, None);
            let _ = GdiFlush();
            result
        };
        if result.as_ref().is_err_and(|e| e.code() == D2DERR_RECREATE_TARGET) {
            self.target = None;
        }
        result
    }

    pub fn dc(&self) -> HDC {
        self.dc
    }

    pub fn bitmap(&self) -> HBITMAP {
        self.bitmap
    }

    /// The pixels, BGRA premultiplied, row after row from the top.
    pub fn pixels(&mut self) -> &mut [u8] {
        let len = (self.width as usize) * (self.height as usize) * 4;
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }
}

impl Drop for Offscreen {
    fn drop(&mut self) {
        self.target = None;
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luminance_picks_readable_text() {
        assert!(luminance(0x000000) < 0.01);
        assert!(luminance(0xffffff) > 0.99);
        assert!(luminance(0x1db954) > 0.3);
    }
}
