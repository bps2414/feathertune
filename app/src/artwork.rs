//! Cover art, shared by the mini player, the album color, share lyrics and ambient mode: the validated
//! artwork URL is downloaded (https on one of the site's image hosts, no redirects, at most 4 MB) and
//! decoded with WIC into a small premultiplied BGRA buffer. The last cover is kept, so two consumers of
//! the same track download it once. Also a soft color field of a cover (`field`) and PNG encoding.
//! Call these from a worker thread, never from the UI thread.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, GUID_WICPixelFormat32bppPBGRA,
    IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant,
    WICBitmapInterpolationModeHighQualityCubic, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, STATFLAG_NONAME, STATSTG,
    STREAM_SEEK_SET,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{Error, Result};

/// Decoded artwork side in pixels: the 80 DIP square of the mini player at up to 200% scale.
const ART_PIXELS: u32 = 160;
const MAX_SOURCE_SIDE: u32 = 8192;
const MAX_SCALED_SIDE: f32 = 1024.0;
const MAX_ART_BYTES: u64 = 4 * 1024 * 1024;

pub struct Art {
    pub url: String,
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA, `width * 4` bytes per row.
    pub pixels: Vec<u8>,
}

static LAST: Mutex<Option<Arc<Art>>> = Mutex::new(None);
/// Cached PNG data URL of `LAST` for lightweight UI previews (settings theme cards), keyed by URL.
static LAST_DATA_URL: Mutex<Option<(String, String)>> = Mutex::new(None);

type InFlightSlot = Arc<(Mutex<Option<std::result::Result<Arc<Art>, String>>>, Condvar)>;
/// Deduplicates simultaneous downloads/decodes of the same cover across consumers (`album_color`, `ambient`, etc.).
static IN_FLIGHT: OnceLock<Mutex<HashMap<String, InFlightSlot>>> = OnceLock::new();

/// Drops transient cached artwork buffers (called when hiding to the tray).
pub fn trim_cache() {
    *LAST_DATA_URL.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The last decoded cover as a `data:image/png;base64,...` URL, without doing any network I/O.
pub fn cached_data_url() -> Option<String> {
    let art = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    if let Some((_, data)) =
        LAST_DATA_URL.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|(u, _)| *u == art.url)
    {
        return Some(data.clone());
    }
    let bytes = png(&art.pixels, art.width, art.height).ok()?;
    let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
    let data = format!("data:image/png;base64,{encoded}");
    *LAST_DATA_URL.lock().unwrap_or_else(|e| e.into_inner()) = Some((art.url.clone(), data.clone()));
    Some(data)
}

/// The decoded cover of `url`. Concurrent callers for the same URL share one HTTP request and WIC decode.
pub fn load(url: &str) -> std::result::Result<Arc<Art>, String> {
    // Same check as the page payload: https on one of the site's image hosts, nothing else.
    let url = crate::player::artwork(url).ok_or("not an artwork URL")?;
    if let Some(art) = LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|a| a.url == url) {
        return Ok(art.clone());
    }
    let map = IN_FLIGHT.get_or_init(|| Mutex::new(HashMap::new()));
    let (slot, leader) = {
        let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = guard.get(&url) {
            (existing.clone(), false)
        } else {
            let created: InFlightSlot = Arc::new((Mutex::new(None), Condvar::new()));
            guard.insert(url.clone(), created.clone());
            (created, true)
        }
    };
    if !leader {
        let mut res = slot.0.lock().unwrap_or_else(|e| e.into_inner());
        while res.is_none() {
            res = slot.1.wait(res).unwrap_or_else(|e| e.into_inner());
        }
        return res.as_ref().expect("set by leader").clone();
    }

    let result = fetch_and_decode(&url);
    if let Ok(art) = &result {
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(art.clone());
    }
    {
        let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(&url);
    }
    {
        let mut res = slot.0.lock().unwrap_or_else(|e| e.into_inner());
        *res = Some(result.clone());
        slot.1.notify_all();
    }
    result
}

fn fetch_and_decode(url: &str) -> std::result::Result<Arc<Art>, String> {
    let mut response = agent().get(url).call().map_err(|e| e.to_string())?;
    if response.status() != 200 {
        return Err(format!("HTTP {}", response.status()));
    }
    let bytes = response.body_mut().with_config().limit(MAX_ART_BYTES).read_to_vec().map_err(|e| e.to_string())?;
    let (width, height, pixels) = decode(&bytes).map_err(|e| e.to_string())?;
    Ok(Arc::new(Art { url: url.to_owned(), width, height, pixels }))
}

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .tls_config(
                    TlsConfig::builder()
                        .provider(TlsProvider::NativeTls)
                        .root_certs(RootCerts::PlatformVerifier)
                        .build(),
                )
                .user_agent(concat!("feathertune/", env!("CARGO_PKG_VERSION")))
                .max_redirects(0)
                .timeout_global(Some(Duration::from_secs(15)))
                .build(),
        )
    })
}

/// Per-thread WIC imaging factory, initialized once so repeated decodes/encodes avoid COM churn.
fn wic_factory() -> Result<IWICImagingFactory> {
    thread_local! {
        // Kept alive for the thread's lifetime (like gfx.rs's Direct2D factory) to avoid COM teardown faults.
        static WIC: OnceCell<ManuallyDrop<IWICImagingFactory>> = const { OnceCell::new() };
    }
    WIC.with(|cell| {
        if let Some(f) = cell.get() {
            return Ok((**f).clone());
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            Ok((**cell.get_or_init(|| ManuallyDrop::new(f))).clone())
        }
    })
}

/// Any format WIC knows, scaled to fit `ART_PIXELS` and converted to premultiplied BGRA.
fn decode(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    let wic = wic_factory()?;
    unsafe {
        let stream = wic.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || w > MAX_SOURCE_SIDE || h > MAX_SOURCE_SIDE {
            return Err(Error::from_hresult(E_FAIL));
        }
        let fit = (ART_PIXELS as f32 / w.min(h) as f32).min(MAX_SCALED_SIDE / w.max(h) as f32).min(1.0);
        let (w, h) = (((w as f32 * fit).round() as u32).max(1), ((h as f32 * fit).round() as u32).max(1));
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
        let converter = wic.CreateFormatConverter()?;
        converter.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let len = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| Error::from_hresult(E_FAIL))?;
        let mut pixels = vec![0u8; len];
        converter.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
        Ok((w, h, pixels))
    }
}

/// The cover's center square shrunk to `cells` × `cells` and blown up to `side` × `side` with a cubic
/// filter: a soft field of its colors, already as blurred as it can get, so it is shown large with no
/// blur. Its colors move away from gray by `saturation` and its light is scaled by `brightness`.
/// Premultiplied BGRA.
pub fn field(art: &Art, cells: u32, side: u32, saturation: f32, brightness: f32) -> Result<Vec<u8>> {
    let wic = wic_factory()?;
    unsafe {
        let source = wic.CreateBitmapFromMemory(
            art.width,
            art.height,
            &GUID_WICPixelFormat32bppPBGRA,
            art.width * 4,
            &art.pixels,
        )?;
        let square = art.width.min(art.height);
        let square = WICRect {
            X: ((art.width - square) / 2) as i32,
            Y: ((art.height - square) / 2) as i32,
            Width: square as i32,
            Height: square as i32,
        };
        let clipper = wic.CreateBitmapClipper()?;
        clipper.Initialize(&source, &square)?;
        let small = wic.CreateBitmapScaler()?;
        small.Initialize(&clipper, cells, cells, WICBitmapInterpolationModeFant)?;
        let big = wic.CreateBitmapScaler()?;
        big.Initialize(&small, side, side, WICBitmapInterpolationModeHighQualityCubic)?;
        let mut pixels = vec![0u8; (side * side * 4) as usize];
        big.CopyPixels(std::ptr::null(), side * 4, &mut pixels)?;
        for px in pixels.as_chunks_mut::<4>().0 {
            let gray = (u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2])) as f32 / 3.0;
            let alpha = f32::from(px[3]);
            for c in &mut px[..3] {
                *c = ((gray + (f32::from(*c) - gray) * saturation) * brightness).clamp(0.0, alpha) as u8;
            }
        }
        Ok(pixels)
    }
}

/// The whole cover shrunk to `side` × `side`, blurred (a Gaussian of `sigma` pixels that fades into
/// transparency at the edges, like a CSS `blur()` of a box), with `saturation` and `brightness` as the CSS
/// filters of those names, and its alpha fading from full at `solid` of the way from the center to the
/// middle of a side to nothing at the side: a glow of the cover to show large behind it, with no filter
/// or mask left for the page to run. BGRA with straight alpha (what `png` takes).
pub fn halo(art: &Art, side: u32, sigma: f32, saturation: f32, brightness: f32, solid: f32) -> Result<Vec<u8>> {
    let wic = wic_factory()?;
    let small = unsafe {
        let source = wic.CreateBitmapFromMemory(
            art.width,
            art.height,
            &GUID_WICPixelFormat32bppPBGRA,
            art.width * 4,
            &art.pixels,
        )?;
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&source, side, side, WICBitmapInterpolationModeFant)?;
        let mut pixels = vec![0u8; (side * side * 4) as usize];
        scaler.CopyPixels(std::ptr::null(), side * 4, &mut pixels)?;
        pixels
    };
    Ok(halo_pixels(&small, side as usize, sigma, saturation, brightness, solid))
}

/// `halo` on a premultiplied BGRA square of `n` × `n` pixels.
fn halo_pixels(src: &[u8], n: usize, sigma: f32, saturation: f32, brightness: f32, solid: f32) -> Vec<u8> {
    let radius = (sigma * 3.0).ceil() as isize;
    let kernel: Vec<f32> = (-radius..=radius).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()).collect();
    let total: f32 = kernel.iter().sum();
    // One pass along `step`; what is outside the square is transparent, so the edges fade out.
    let blur = |from: &[f32], step: usize, lines: usize| {
        let mut to = vec![0.0f32; from.len()];
        for line in 0..n {
            for at in 0..n {
                let mut sum = [0.0f32; 4];
                for (k, w) in kernel.iter().enumerate() {
                    let i = at as isize + k as isize - radius;
                    if i < 0 || i >= n as isize {
                        continue;
                    }
                    let p = (line * lines + i as usize * step) * 4;
                    for c in 0..4 {
                        sum[c] += from[p + c] * w;
                    }
                }
                let p = (line * lines + at * step) * 4;
                for c in 0..4 {
                    to[p + c] = sum[c] / total;
                }
            }
        }
        to
    };
    let floats: Vec<f32> = src.iter().map(|&b| f32::from(b)).collect();
    let rows = blur(&floats, 1, n);
    let both = blur(&rows, n, 1);
    let mut out = vec![0u8; n * n * 4];
    let half = n as f32 / 2.0;
    for y in 0..n {
        for x in 0..n {
            let p = (y * n + x) * 4;
            let alpha = both[p + 3];
            if alpha <= 0.0 {
                continue;
            }
            // Straight color, then the two CSS filters: saturate (its luminance matrix) and brightness.
            let [b, g, r] = [0, 1, 2].map(|c| both[p + c] / alpha * 255.0);
            let luma = 0.213 * r + 0.715 * g + 0.072 * b;
            for (c, v) in [b, g, r].into_iter().enumerate() {
                out[p + c] = ((luma + (v - luma) * saturation) * brightness).round().clamp(0.0, 255.0) as u8;
            }
            let far = ((x as f32 + 0.5 - half).hypot(y as f32 + 0.5 - half) / half).min(1.0);
            let mask = if far <= solid { 1.0 } else { (1.0 - far) / (1.0 - solid) };
            out[p + 3] = (alpha * mask).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// Smooth atmospheric backdrop for Stage (`stage.rs`): crops the cover's center square (trimming 4:3
/// letterbox bars when present), scales to `side` × `side`, applies a clamped-edge separable Gaussian blur
/// (so there are no 8×8 blocks and no dark frame borders), and applies filmic tonal grading with a ceiling
/// on brightness so light lyrics always stay readable even on bright white covers. Straight BGRA for `png`.
pub fn stage_backdrop(art: &Art, side: u32, sigma: f32) -> Result<Vec<u8>> {
    let wic = wic_factory()?;
    let small = unsafe {
        let source = wic.CreateBitmapFromMemory(
            art.width,
            art.height,
            &GUID_WICPixelFormat32bppPBGRA,
            art.width * 4,
            &art.pixels,
        )?;
        // Classic 4:3 video thumbnails (e.g. 480x360) often bake black letterbox bars at top and bottom.
        let ratio = art.width as f32 / art.height.max(1) as f32;
        let crop_side = if (1.28..=1.39).contains(&ratio) {
            ((art.width as f32 * 9.0 / 16.0).round() as u32).min(art.height).max(1)
        } else {
            art.width.min(art.height)
        };
        let rect = WICRect {
            X: ((art.width - crop_side) / 2) as i32,
            Y: ((art.height - crop_side) / 2) as i32,
            Width: crop_side as i32,
            Height: crop_side as i32,
        };
        let clipper = wic.CreateBitmapClipper()?;
        clipper.Initialize(&source, &rect)?;
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&clipper, side, side, WICBitmapInterpolationModeFant)?;
        let mut pixels = vec![0u8; (side * side * 4) as usize];
        scaler.CopyPixels(std::ptr::null(), side * 4, &mut pixels)?;
        pixels
    };
    Ok(backdrop_pixels(&small, side as usize, sigma))
}

/// Separable clamped-edge Gaussian blur + filmic tonal grading on a premultiplied BGRA square.
fn backdrop_pixels(src: &[u8], n: usize, sigma: f32) -> Vec<u8> {
    let radius = (sigma * 2.5).ceil() as isize;
    let kernel: Vec<f32> = (-radius..=radius).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()).collect();
    let total: f32 = kernel.iter().sum();
    let blur = |from: &[f32], step: usize, lines: usize| {
        let mut to = vec![0.0f32; from.len()];
        for line in 0..n {
            for at in 0..n {
                let mut sum = [0.0f32; 3];
                for (k, &w) in kernel.iter().enumerate() {
                    let i = (at as isize + k as isize - radius).clamp(0, n as isize - 1) as usize;
                    let p = (line * lines + i * step) * 3;
                    for c in 0..3 {
                        sum[c] += from[p + c] * w;
                    }
                }
                let p = (line * lines + at * step) * 3;
                for c in 0..3 {
                    to[p + c] = sum[c] / total;
                }
            }
        }
        to
    };
    // Unpremultiply to 0..1 RGB (stored in B, G, R order).
    let mut rgb = vec![0.0f32; n * n * 3];
    for i in 0..n * n {
        let a = f32::from(src[i * 4 + 3]).max(1.0);
        rgb[i * 3] = f32::from(src[i * 4]) / a;
        rgb[i * 3 + 1] = f32::from(src[i * 4 + 1]) / a;
        rgb[i * 3 + 2] = f32::from(src[i * 4 + 2]) / a;
    }
    let rows = blur(&rgb, 1, n);
    let both = blur(&rows, n, 1);

    // Measure average luminance so very bright or very dark covers both land in a rich cinema range.
    let avg_luma: f32 = both.as_chunks::<3>().0.iter().map(|[b, g, r]| 0.213 * r + 0.715 * g + 0.072 * b).sum::<f32>()
        / (n * n).max(1) as f32;
    let exposure = if avg_luma > 0.45 {
        (0.28 / avg_luma).clamp(0.32, 0.7)
    } else if avg_luma < 0.08 {
        1.25
    } else {
        0.64
    };

    let mut out = vec![0u8; n * n * 4];
    for i in 0..n * n {
        let (b, g, r) = (both[i * 3], both[i * 3 + 1], both[i * 3 + 2]);
        let luma = 0.213 * r + 0.715 * g + 0.072 * b;
        // Rich saturation without blowing out highlights, then soft-knee filmic roll-off and dark floor.
        let grade = |v: f32| {
            let sat = (luma + (v - luma) * 1.42).max(0.0);
            let exp = sat * exposure;
            let rolled = exp / (1.0 + exp * 0.75);
            // Deep cinema lift so darks stay velvety (never pure crushed black noise).
            (rolled.min(0.46) * 255.0).round().clamp(0.0, 255.0) as u8
        };
        out[i * 4] = grade(b);
        out[i * 4 + 1] = grade(g);
        out[i * 4 + 2] = grade(r);
        out[i * 4 + 3] = 255;
    }
    out
}

/// A picture file center-cropped and scaled to exactly `w` × `h`, premultiplied BGRA.
pub fn cover(bytes: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    let wic = wic_factory()?;
    unsafe {
        let stream = wic.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let (mut fw, mut fh) = (0, 0);
        frame.GetSize(&mut fw, &mut fh)?;
        if fw == 0 || fh == 0 || fw > MAX_SOURCE_SIDE || fh > MAX_SOURCE_SIDE || w == 0 || h == 0 {
            return Err(Error::from_hresult(E_FAIL));
        }
        let k = (fw as f32 / w as f32).min(fh as f32 / h as f32);
        let (cw, ch) = (((w as f32 * k) as u32).clamp(1, fw), ((h as f32 * k) as u32).clamp(1, fh));
        let crop =
            WICRect { X: ((fw - cw) / 2) as i32, Y: ((fh - ch) / 2) as i32, Width: cw as i32, Height: ch as i32 };
        // Converted first: the scaler averages real colors, not a palette's indices.
        let converter = wic.CreateFormatConverter()?;
        converter.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let clipper = wic.CreateBitmapClipper()?;
        clipper.Initialize(&converter, &crop)?;
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&clipper, w, h, WICBitmapInterpolationModeFant)?;
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        scaler.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
        Ok(pixels)
    }
}

fn luma(px: &[u8; 4]) -> f32 {
    0.114 * f32::from(px[0]) + 0.587 * f32::from(px[1]) + 0.299 * f32::from(px[2])
}

/// The range of light in a picture, without its darkest and lightest 2%.
fn luma_range(pixels: &[u8]) -> (f32, f32) {
    let mut bins = [0usize; 256];
    for px in pixels.as_chunks::<4>().0 {
        bins[luma(px) as usize & 255] += 1;
    }
    let skip = pixels.len() / 4 / 50;
    let at = |mut order: Box<dyn Iterator<Item = usize>>| {
        let mut seen = 0;
        order
            .find(|i| {
                seen += bins[*i];
                seen > skip
            })
            .unwrap_or(0) as f32
    };
    let (lo, hi) = (at(Box::new(0..256)), at(Box::new((0..256).rev())));
    (lo, hi.max(lo + 1.0))
}

/// Four colors of a picture from dark to light: the average of the pixels around each quarter of its
/// range of light. A flat picture's missing ones are mixed from the others.
pub fn ramp(pixels: &[u8]) -> [u32; 4] {
    let (lo, hi) = luma_range(pixels);
    let mut sums = [[0u64; 4]; 4];
    for px in pixels.as_chunks::<4>().0 {
        let i = (((luma(px) - lo) / (hi - lo)).clamp(0.0, 1.0) * 3.0).round() as usize;
        for c in 0..3 {
            sums[i][c] += u64::from(px[c]);
        }
        sums[i][3] += 1;
    }
    let mean: [Option<u32>; 4] = sums.map(|s| {
        let c = |i: usize| s[i].checked_div(s[3]).map(|v| v as u32);
        Some(c(2)? << 16 | c(1)? << 8 | c(0)?)
    });
    std::array::from_fn(|i| {
        let below = (0..=i).rev().find_map(|k| mean[k].map(|c| (k, c)));
        let above = (i..4).find_map(|k| mean[k].map(|c| (k, c)));
        match (below, above) {
            (Some((a, ca)), Some((b, cb))) if b > a => crate::gfx::lerp_color(ca, cb, (i - a) as f32 / (b - a) as f32),
            (Some((_, c)), _) | (_, Some((_, c))) => c,
            (None, None) => 0,
        }
    })
}

/// The threshold of an 8×8 ordered (Bayer) dither at `x`, `y`: 64 even steps, between 0 and 1.
pub fn bayer(x: usize, y: usize) -> f32 {
    let mut v = 0;
    for bit in 0..3 {
        let (xb, yb) = ((x >> bit) & 1, (y >> bit) & 1);
        v |= ((xb ^ yb) << 1 | yb) << (2 * (2 - bit));
    }
    (v as f32 + 0.5) / 64.0
}

/// A picture (premultiplied BGRA, rows of `w` pixels) dithered by its light into the four colors of `ramp`.
pub fn dither(pixels: &[u8], w: usize, ramp: &[u32; 4]) -> Vec<u8> {
    let (lo, hi) = luma_range(pixels);
    let mut out = Vec::with_capacity(pixels.len());
    for (n, px) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let level = ((luma(px) - lo) / (hi - lo)).clamp(0.0, 1.0) * 3.0;
        let i = level as usize;
        let c = ramp[(i + usize::from(level - i as f32 > bayer(n % w, n / w))).min(3)];
        out.extend([c as u8, (c >> 8) as u8, (c >> 16) as u8, 255]);
    }
    out
}

/// Blurs a picture (premultiplied BGRA, rows of `w` pixels) with three box passes of `radius`, edges clamped.
pub fn soften(pixels: &[u8], w: usize, radius: usize) -> Vec<u8> {
    let h = pixels.len() / 4 / w;
    // One pass along lines of `len` pixels, `step` apart.
    let pass = |from: &[u8], len: usize, step: usize, lines: usize, line_step: usize| {
        let mut to = vec![0u8; from.len()];
        let span = (radius * 2 + 1) as u32;
        for line in 0..lines {
            let at = |i: isize| (line * line_step + i.clamp(0, len as isize - 1) as usize * step) * 4;
            for c in 0..4 {
                let r = radius as isize;
                let mut sum: u32 = (-r..=r).map(|i| u32::from(from[at(i) + c])).sum();
                for i in 0..len as isize {
                    to[at(i) + c] = (sum / span) as u8;
                    sum = sum + u32::from(from[at(i + r + 1) + c]) - u32::from(from[at(i - r) + c]);
                }
            }
        }
        to
    };
    let mut out = pixels.to_vec();
    for _ in 0..3 {
        out = pass(&out, w, 1, h, w);
        out = pass(&out, h, w, w, 1);
    }
    out
}

/// Encodes top-down BGRA pixels (straight alpha) as PNG.
pub fn png(pixels: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    let wic = wic_factory()?;
    unsafe {
        let stream = SHCreateMemStream(None).ok_or_else(|| Error::from_hresult(E_FAIL))?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let frame = frame.ok_or_else(|| Error::from_hresult(E_FAIL))?;
        frame.Initialize(options.as_ref())?;
        frame.SetSize(w, h)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        if format != GUID_WICPixelFormat32bppBGRA {
            return Err(Error::from_hresult(E_FAIL));
        }
        frame.WritePixels(h, w * 4, pixels)?;
        frame.Commit()?;
        encoder.Commit()?;
        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME)?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0u8; stat.cbSize as usize];
        let mut read = 0u32;
        stream.Read(bytes.as_mut_ptr().cast(), bytes.len() as u32, Some(&mut read)).ok()?;
        bytes.truncate(read as usize);
        Ok(bytes)
    }
}

/// `url` asking its host for a `side` × `side` picture, when the host scales pictures by a suffix
/// (`…=w544-h544-l90-rj`, `…=s120`); anything else as it is.
pub fn sized(url: &str, side: u32) -> String {
    let Some(at) = url.rfind('=').filter(|at| *at > url.rfind('/').unwrap_or(0)) else { return url.to_owned() };
    let suffix = &url[at + 1..];
    let scaled = suffix.starts_with(['w', 's']) && suffix[1..].starts_with(|c: char| c.is_ascii_digit());
    if scaled { format!("{}=w{side}-h{side}-l90-rj", &url[..at]) } else { url.to_owned() }
}

/// The cover of `url` as its file, asked at `side` px where the host can scale it (`sized`); the same
/// checks as `load` (an artwork host, no redirects, at most 4 MB). Worker thread.
pub fn fetch(url: &str, side: u32) -> std::result::Result<Vec<u8>, String> {
    let url = crate::player::artwork(url).ok_or("not an artwork URL")?;
    let mut response = agent().get(&sized(&url, side)).call().map_err(|e| e.to_string())?;
    if response.status() != 200 {
        return Err(format!("HTTP {}", response.status()));
    }
    response.body_mut().with_config().limit(MAX_ART_BYTES).read_to_vec().map_err(|e| e.to_string())
}

/// A cover's look as a background in the fewest colors (share lyrics): one color; a linear gradient (a
/// CSS angle and three stops); a radial one (center outwards); or, when neither explains it, a mesh of
/// its four corners and its center. Colors as `#rrggbb`.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Backdrop {
    Flat { color: String },
    Linear { angle: f32, stops: [String; 3] },
    Radial { stops: [String; 3] },
    Mesh { corners: [String; 4], center: String },
}

/// Cells per side of the grid a backdrop is fitted on.
const FIT_GRID: usize = 12;
/// Below this spread (Oklab distance, root mean square) a cover is one color.
const FLAT_SPREAD: f32 = 0.025;
/// The share of the color variance a gradient must explain to be chosen.
const GRADIENT_FIT: f32 = 0.78;

type Lab = [f32; 3];

fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn from_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// sRGB (0–1) to Oklab.
fn oklab([r, g, b]: [f32; 3]) -> Lab {
    let (r, g, b) = (to_linear(r), to_linear(g), to_linear(b));
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_99 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn lab_hex([l, a, b]: Lab) -> String {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let r = 4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_;
    let g = -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_;
    let bl = -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_;
    let byte = |c: f32| (from_linear(c) * 255.0).round() as u32;
    format!("#{:06x}", byte(r) << 16 | byte(g) << 8 | byte(bl))
}

/// The cover's center square averaged into `FIT_GRID` × `FIT_GRID` cells, in Oklab, row by row.
fn fit_grid(art: &Art) -> Vec<Lab> {
    let side = art.width.min(art.height) as usize;
    let (x0, y0) = ((art.width as usize - side) / 2, (art.height as usize - side) / 2);
    let mut out = Vec::with_capacity(FIT_GRID * FIT_GRID);
    for gy in 0..FIT_GRID {
        for gx in 0..FIT_GRID {
            let (xa, xb) = (gx * side / FIT_GRID, ((gx + 1) * side / FIT_GRID).max(gx * side / FIT_GRID + 1));
            let (ya, yb) = (gy * side / FIT_GRID, ((gy + 1) * side / FIT_GRID).max(gy * side / FIT_GRID + 1));
            let mut sum = [0f32; 3];
            let mut n = 0f32;
            for y in ya..yb.min(side) {
                for x in xa..xb.min(side) {
                    let at = ((y0 + y) * art.width as usize + x0 + x) * 4;
                    let px = &art.pixels[at..at + 4];
                    let alpha = f32::from(px[3]).max(1.0);
                    let c = [f32::from(px[2]) / alpha, f32::from(px[1]) / alpha, f32::from(px[0]) / alpha];
                    // Averaged in linear light, like a blur would.
                    for (s, v) in sum.iter_mut().zip(c) {
                        *s += to_linear(v.min(1.0));
                    }
                    n += 1.0;
                }
            }
            let avg = sum.map(|s| from_linear(s / n.max(1.0)));
            out.push(oklab(avg));
        }
    }
    out
}

fn distance2(a: Lab, b: Lab) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum()
}

/// The three colors at 0, ½ and 1 (with straight lines between them) that best draw `colors` along
/// `positions` (0–1), and the squared error left; `None` when the positions are all the same.
fn fit_profile(positions: &[f32], colors: &[Lab]) -> Option<([Lab; 3], f32)> {
    let hats = |s: f32| [(1.0 - 2.0 * s).max(0.0), 1.0 - (2.0 * s - 1.0).abs(), (2.0 * s - 1.0).max(0.0)];
    let mut a = [[0f32; 3]; 3];
    let mut rhs = [[0f32; 3]; 3];
    for (s, c) in positions.iter().zip(colors) {
        let h = hats(*s);
        for i in 0..3 {
            for j in 0..3 {
                a[i][j] += h[i] * h[j];
            }
            for (k, v) in c.iter().enumerate() {
                rhs[i][k] += h[i] * v;
            }
        }
    }
    let det = |m: [[f32; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(a);
    if d.abs() < 1e-6 {
        return None;
    }
    // Cramer's rule, per channel.
    let mut stops = [[0f32; 3]; 3];
    for k in 0..3 {
        for i in 0..3 {
            let mut m = a;
            for (row, r) in m.iter_mut().zip(&rhs) {
                row[i] = r[k];
            }
            stops[i][k] = det(m) / d;
        }
    }
    let error = positions
        .iter()
        .zip(colors)
        .map(|(s, c)| {
            let h = hats(*s);
            let drawn: Lab = std::array::from_fn(|k| (0..3).map(|i| h[i] * stops[i][k]).sum());
            distance2(drawn, *c)
        })
        .sum();
    Some((stops, error))
}

/// Positions stretched to 0–1.
fn normalized(mut values: Vec<f32>) -> Vec<f32> {
    let (lo, hi) = values.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    let span = (hi - lo).max(1e-6);
    for v in &mut values {
        *v = (*v - lo) / span;
    }
    values
}

pub fn backdrop(art: &Art) -> Backdrop {
    backdrop_of(&fit_grid(art))
}

fn backdrop_of(grid: &[Lab]) -> Backdrop {
    let n = grid.len() as f32;
    let mean: Lab = std::array::from_fn(|k| grid.iter().map(|c| c[k]).sum::<f32>() / n);
    let variance: f32 = grid.iter().map(|c| distance2(*c, mean)).sum();
    if (variance / n).sqrt() < FLAT_SPREAD {
        return Backdrop::Flat { color: lab_hex(mean) };
    }
    let centers: Vec<(f32, f32)> = (0..grid.len())
        .map(|i| {
            (
                ((i % FIT_GRID) as f32 + 0.5) / FIT_GRID as f32 - 0.5,
                ((i / FIT_GRID) as f32 + 0.5) / FIT_GRID as f32 - 0.5,
            )
        })
        .collect();
    let mut best: Option<(f32, [Lab; 3], f32)> = None;
    for step in 0..24 {
        let a = step as f32 * std::f32::consts::PI / 24.0;
        let (dx, dy) = (a.cos(), a.sin());
        let along = normalized(centers.iter().map(|(x, y)| x * dx + y * dy).collect());
        if let Some((stops, error)) = fit_profile(&along, grid)
            && best.as_ref().is_none_or(|b| error < b.2)
        {
            // The CSS angle of the direction (x right, y down): 0deg points up, 90deg right.
            let angle = dx.atan2(-dy).to_degrees().rem_euclid(360.0);
            best = Some((angle, stops, error));
        }
    }
    let radial = fit_profile(&normalized(centers.iter().map(|(x, y)| x.hypot(*y)).collect()), grid);
    let explained = |error: f32| 1.0 - error / variance;
    let linear_fit = best.as_ref().map_or(0.0, |b| explained(b.2));
    let radial_fit = radial.as_ref().map_or(0.0, |r| explained(r.1));
    if linear_fit >= GRADIENT_FIT
        && linear_fit + 0.02 >= radial_fit
        && let Some((angle, stops, _)) = best
    {
        return Backdrop::Linear { angle: angle.round(), stops: stops.map(lab_hex) };
    }
    if radial_fit >= GRADIENT_FIT
        && let Some((stops, _)) = radial
    {
        return Backdrop::Radial { stops: stops.map(lab_hex) };
    }
    // The average of a block of cells around each corner and the center.
    let block = FIT_GRID / 3;
    let average = |x0: usize, y0: usize| -> String {
        let cells: Vec<Lab> = (y0..y0 + block)
            .flat_map(|y| (x0..x0 + block).map(move |x| (x, y)))
            .map(|(x, y)| grid[y * FIT_GRID + x])
            .collect();
        lab_hex(std::array::from_fn(|k| cells.iter().map(|c| c[k]).sum::<f32>() / cells.len() as f32))
    };
    let far = FIT_GRID - block;
    Backdrop::Mesh {
        corners: [average(0, 0), average(far, 0), average(far, far), average(0, far)],
        center: average(block, block),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art(side: u32, color: impl Fn(f32, f32) -> [u8; 3]) -> Art {
        let mut pixels = Vec::with_capacity((side * side * 4) as usize);
        for y in 0..side {
            for x in 0..side {
                let [r, g, b] = color((x as f32 + 0.5) / side as f32, (y as f32 + 0.5) / side as f32);
                pixels.extend([b, g, r, 255]);
            }
        }
        Art { url: String::new(), width: side, height: side, pixels }
    }

    fn mix(a: u8, b: u8, t: f32) -> u8 {
        (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8
    }

    #[test]
    fn a_backdrop_follows_the_cover() {
        match backdrop(&art(48, |_, _| [30, 60, 90])) {
            Backdrop::Flat { color } => assert!(["#1e3c5a", "#1e3c59", "#1d3c5a"].contains(&color.as_str()), "{color}"),
            other => panic!("{other:?}"),
        }
        // Left to right, red to blue: 90deg, red first.
        match backdrop(&art(48, |x, _| [mix(220, 20, x), 30, mix(20, 220, x)])) {
            Backdrop::Linear { angle, stops } => {
                assert!(angle == 90.0 || angle == 270.0, "{angle}");
                let red_first = stops[0].as_str() > stops[2].as_str();
                assert_eq!(red_first, angle == 90.0, "{stops:?}");
            }
            other => panic!("{other:?}"),
        }
        // Top left to bottom right.
        match backdrop(&art(48, |x, y| [40, mix(20, 200, (x + y) / 2.0), 120])) {
            Backdrop::Linear { angle, .. } => assert!(angle == 135.0 || angle == 315.0, "{angle}"),
            other => panic!("{other:?}"),
        }
        // A light center fading to dark sides.
        let glow = |x: f32, y: f32| {
            let r = ((x - 0.5).hypot(y - 0.5) / std::f32::consts::FRAC_1_SQRT_2).min(1.0);
            [mix(240, 20, r), mix(200, 10, r), mix(120, 40, r)]
        };
        assert!(matches!(backdrop(&art(48, glow)), Backdrop::Radial { .. }));
        // Four flat quarters of unrelated colors: no gradient explains it.
        let quarters = |x: f32, y: f32| match (x < 0.5, y < 0.5) {
            (true, true) => [230, 30, 30],
            (false, true) => [30, 200, 40],
            (true, false) => [20, 40, 220],
            (false, false) => [240, 220, 30],
        };
        match backdrop(&art(48, quarters)) {
            Backdrop::Mesh { corners, .. } => assert!(corners[0].starts_with("#e"), "{corners:?}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn scalable_cover_urls_ask_for_the_size() {
        assert_eq!(
            sized("https://lh3.googleusercontent.com/abc=w544-h544-l90-rj", 1200),
            "https://lh3.googleusercontent.com/abc=w1200-h1200-l90-rj"
        );
        assert_eq!(sized("https://yt3.ggpht.com/x=s120", 800), "https://yt3.ggpht.com/x=w800-h800-l90-rj");
        let thumb = "https://i.ytimg.com/vi/abc/hqdefault.jpg";
        assert_eq!(sized(thumb, 1200), thumb);
        assert_eq!(sized("https://i.ytimg.com/vi/a=b/x.jpg", 1200), "https://i.ytimg.com/vi/a=b/x.jpg");
    }

    #[test]
    fn a_dither_uses_only_its_colors_and_keeps_the_light() {
        let mut seen: Vec<u32> = (0..64).map(|i| (bayer(i % 8, i / 8) * 64.0) as u32).collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..64).collect::<Vec<_>>());
        let (w, h) = (64usize, 32usize);
        let gradient: Vec<u8> = (0..w * h).flat_map(|n| [(n % w * 4) as u8; 3].into_iter().chain([255])).collect();
        let ramp = ramp(&gradient);
        assert!(ramp.windows(2).all(|c| c[0] < c[1]), "{ramp:x?}");
        let out = dither(&gradient, w, &ramp);
        let color = |px: &[u8; 4]| u32::from(px[2]) << 16 | u32::from(px[1]) << 8 | u32::from(px[0]);
        assert!(out.as_chunks::<4>().0.iter().all(|px| ramp.contains(&color(px))));
        assert_eq!(color(&out.as_chunks::<4>().0[0]), ramp[0]);
        assert_eq!(color(&out.as_chunks::<4>().0[w - 1]), ramp[3]);
        // A flat picture is one color, blurred or not.
        let flat = [10u8, 20, 30, 255].repeat(w * h);
        assert_eq!(soften(&flat, w, 4), flat);
        assert_eq!(super::ramp(&flat), [0x1e140a; 4]);
    }

    #[test]
    fn the_halo_is_solid_in_the_middle_and_gone_at_the_sides() {
        // An opaque square of one color (premultiplied BGRA).
        let n = 32;
        let src: Vec<u8> = [40u8, 80, 200, 255].repeat(n * n);
        let out = halo_pixels(&src, n, 1.5, 1.0, 1.0, 0.45);
        let at = |x: usize, y: usize| &out[(y * n + x) * 4..(y * n + x) * 4 + 4];
        // The color is kept where there is any, and the middle is opaque.
        assert_eq!(at(n / 2, n / 2), [40, 80, 200, 255]);
        // Halfway out the alpha is on its way down; at a side and in a corner nothing is left.
        let mid = at(n / 2 + n * 3 / 8, n / 2)[3];
        assert!(mid > 0 && mid < 255, "{mid}");
        assert!(at(n - 1, n / 2)[3] < 16 && at(0, 0)[3] == 0);
        // Brightness scales the color only.
        let dark = halo_pixels(&src, n, 1.5, 1.0, 0.5, 0.45);
        assert_eq!(&dark[(n / 2 * n + n / 2) * 4..][..4], [20, 40, 100, 255]);
    }

    #[test]
    fn stage_backdrop_stays_opaque_smooth_and_readable_on_white_covers() {
        let n = 16;
        // Pure white cover: must be graded down so white lyrics remain readable, with opaque edges.
        let white: Vec<u8> = [255u8, 255, 255, 255].repeat(n * n);
        let out = backdrop_pixels(&white, n, 2.0);
        assert_eq!(out.len(), n * n * 4);
        for px in out.as_chunks::<4>().0 {
            assert_eq!(px[3], 255);
            assert!(px[0] <= 120 && px[1] <= 120 && px[2] <= 120, "{px:?}");
        }
        // Colored cover: edges must not darken to transparent black (clamped blur).
        let vivid: Vec<u8> = [200u8, 80, 40, 255].repeat(n * n);
        let out = backdrop_pixels(&vivid, n, 2.0);
        assert_eq!(&out[0..4], &out[(n / 2 * n + n / 2) * 4..][..4]);
    }

    #[test]
    fn png_round_trips_and_decode_rejects_oversized_frames() {
        let src = [40u8, 80, 200, 255].repeat(4 * 4);
        let bytes = png(&src, 4, 4).unwrap();
        let (w, h, out) = decode(&bytes).unwrap();
        assert_eq!((w, h, out.len()), (4, 4, 64));

        // Craft a 10000x10000 PNG IHDR and confirm decode rejects before WIC allocates gigabytes.
        let mut big = bytes.clone();
        if big.len() > 24 {
            big[16..20].copy_from_slice(&10_000u32.to_be_bytes());
            big[20..24].copy_from_slice(&10_000u32.to_be_bytes());
            assert!(decode(&big).is_err());
        }
    }
}
