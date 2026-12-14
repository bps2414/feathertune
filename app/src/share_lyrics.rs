//! Share (plugin `share_lyrics`): an editor window that turns the current track into a picture or a
//! video to share. Three modes: Song (the cover and the track, no lyrics), Lyrics (any lines, up to eight,
//! skips marked) and Video (a run of lines, animated word by word on the lyrics'
//! own times). Templates, the background, the type, the cover and info, a translation into any language,
//! effects and the video's animation are chosen in the window and can be saved as styles.
//!
//! - Our own HTML/CSS/JS (`app/share/`, compiled in), served by the `feathertune` scheme like the settings
//!   window (settings_window.rs): only the webview labelled `share` gets these files and the `share_*`
//!   commands (`capabilities/share-window.json`), and each command checks the label too. It is created
//!   when opened and destroyed when closed, so it costs nothing closed.
//! - Rust gives it data (`share_get`): the track, the cover file (asked large from its host), the cover's
//!   backdrop (`artwork::backdrop`: one color, a linear or radial gradient, or a mesh) and colors, the
//!   synced lines with their word times, the track's measured facts (tempo, first beat, loudness envelope:
//!   numbers only), the installed fonts and the saved styles (`share.json` in the profile). A translation
//!   into another language than the Lyrics tab's comes from `share_translate` (lyrics::translation_for).
//! - The window draws everything on a canvas: the picture and every frame of a video. A video is drawn
//!   frame by frame, not recorded in real time, so each word lands on its own time; it is encoded with
//!   WebCodecs (H.264) in the window and put in an MP4 here (mp4.rs), or encoded as a GIF in the window.
//!   **No audio**: the app never records or re-encodes the page's audio. The window shows where in the
//!   song the clip starts, so it can be matched with the music where it is posted.
//! - Files go to Downloads (`share_save`); a picture also to the clipboard, as a DIB and as "PNG"
//!   (`share_copy`), which chat apps and browsers prefer.
//! - Nothing runs while it is open but idle: the video preview plays only when asked, and stops while the
//!   window is hidden.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use base64::Engine;
use serde_json::{Value, json};
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, Manager, Url, Webview, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::core::w;

use crate::i18n::t;
use crate::lyrics::{Lyrics, track_key};
use crate::player::Player;
use crate::settings::Live;
use crate::{artwork, mp4};

pub const LABEL: &str = "share";
const ORIGIN: &str = "http://feathertune.localhost";
/// The cover is asked this large from hosts that scale it.
const COVER_SIDE: u32 = 1200;
const PREFS_FILE: &str = "share.json";
const MAX_PREFS_BYTES: usize = 512 * 1024;
/// A saved file at most (a 60 s video at a high bitrate is well under it).
const MAX_FILE_BYTES: usize = 512 * 1024 * 1024;
const MAX_PICTURE_SIDE: u32 = 8192;

const FILES: &[(&str, &str, &[u8])] = &[
    ("/", "text/html; charset=utf-8", include_bytes!("../share/index.html")),
    ("/share.css", "text/css; charset=utf-8", include_bytes!("../share/share.css")),
    ("/share.js", "text/javascript; charset=utf-8", include_bytes!("../share/share.js")),
    ("/render.js", "text/javascript; charset=utf-8", include_bytes!("../share/render.js")),
    ("/export.js", "text/javascript; charset=utf-8", include_bytes!("../share/export.js")),
];

/// The window's file at `path`: its own, or one of the stage's bundled fonts (`/fonts/<family>[-italic].woff2`).
pub fn file(path: &str) -> Option<(&'static str, &'static [u8])> {
    if let Some((_, mime, body)) = FILES.iter().find(|(p, _, _)| *p == path) {
        return Some((mime, body));
    }
    let name = path.strip_prefix("/fonts/")?.strip_suffix(".woff2")?;
    let (family, style) = name.strip_suffix("-italic").map_or((name, "normal"), |f| (f, "italic"));
    crate::stage::bundled_font(family, style).map(|bytes| ("font/woff2", bytes))
}

static APP: OnceLock<AppHandle> = OnceLock::new();
/// The cover last sent: (artwork URL, data URL, backdrop, colors).
static COVER: Mutex<Option<(String, Value, Value, Value)>> = Mutex::new(None);
/// The files saved while the app runs: the only ones `share_reveal` shows.
static SAVED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Whether the share editor window is currently open.
pub fn is_open(app: &AppHandle) -> bool {
    app.get_webview_window(LABEL).is_some()
}

/// Opens the window on Lyrics, or brings it to the front. Does nothing when the plugin is off.
pub fn open(app: &AppHandle) {
    open_mode(app, "lyrics");
}

/// Opens the window on Song.
pub fn open_song(app: &AppHandle) {
    open_mode(app, "song");
}

/// `mode` is a fixed word (it goes into a script as it is).
fn open_mode(app: &AppHandle, mode: &'static str) {
    if !app.state::<Live>().plugin("share_lyrics") {
        return;
    }
    crate::lyrics::wake();
    let _ = APP.set(app.clone());
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.eval(format!("window.dispatchEvent(new CustomEvent('share-mode', {{ detail: '{mode}' }}))"));
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    // Built off the main thread: creating a webview from inside an event handler can deadlock on Windows.
    let app = app.clone();
    let url: Url = format!("{ORIGIN}/#{mode}").parse().expect("static URL");
    std::thread::spawn(move || {
        let live = app.state::<Live>();
        let main =
            app.get_window("main").filter(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false));
        let builder = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::CustomProtocol(url))
            .title(t("Share"))
            .inner_size(1240.0, 800.0)
            .min_inner_size(900.0, 600.0)
            .visible(false)
            .theme(Some(tauri::Theme::Dark))
            .data_directory(live.profile.clone())
            .additional_browser_args(&live.browser_args)
            .on_navigation(|url| url.origin().ascii_serialization() == ORIGIN)
            .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny);
        match builder.build() {
            Ok(window) => {
                crate::lyrics::wake();
                crate::settings_window::place(&window, main.as_ref());
                let _ = window.show();
                let _ = window.set_focus();
            }
            Err(e) => eprintln!("share window: {e}"),
        }
    });
}

/// Closes the window if it is open (game mode). Any thread.
pub fn close(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.destroy();
    }
}

/// The lyrics changed (lyrics.rs): the open window asks `share_get` again. Any thread.
pub fn refresh() {
    if let Some(w) = APP.get().and_then(|app| app.get_webview_window(LABEL)) {
        let _ = w.eval("window.dispatchEvent(new Event('share-refresh'))");
    }
}

fn guard(webview: &Webview) -> Result<(), String> {
    if webview.label() == LABEL { Ok(()) } else { Err("not allowed".into()) }
}

/// The picture file's kind from its first bytes, for a data URL.
fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xff, 0xd8, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

/// The cover of `url` as a data URL, its backdrop and its colors (kept for the last cover).
fn cover(url: &str) -> (Value, Value, Value) {
    if let Some((_, data, backdrop, colors)) = COVER.lock().unwrap().as_ref().filter(|c| c.0 == url) {
        return (data.clone(), backdrop.clone(), colors.clone());
    }
    let art = artwork::load(url).map_err(|e| eprintln!("share: artwork not loaded: {e}")).ok();
    let file = artwork::fetch(url, COVER_SIDE)
        .map_err(|e| eprintln!("share: large cover not loaded: {e}"))
        .ok()
        .and_then(|bytes| image_mime(&bytes).map(|mime| (mime, bytes)))
        .or_else(|| {
            art.as_ref()
                .and_then(|a| artwork::png(&unpremultiply(&a.pixels), a.width, a.height).ok())
                .map(|b| ("image/png", b))
        });
    let data = file.map_or(Value::Null, |(mime, bytes)| {
        json!(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
    });
    let backdrop = art.as_ref().map_or(Value::Null, |a| json!(artwork::backdrop(a)));
    let colors = art.as_ref().map_or(Value::Null, |a| crate::album_color::share_colors(a));
    if !data.is_null() {
        *COVER.lock().unwrap() = Some((url.to_owned(), data.clone(), backdrop.clone(), colors.clone()));
    }
    (data, backdrop, colors)
}

/// Premultiplied BGRA to straight (what `artwork::png` takes).
fn unpremultiply(pixels: &[u8]) -> Vec<u8> {
    let mut out = pixels.to_vec();
    for px in out.as_chunks_mut::<4>().0 {
        if px[3] > 0 && px[3] < 255 {
            let a = f32::from(px[3]);
            for c in &mut px[..3] {
                *c = (f32::from(*c) * 255.0 / a).round().min(255.0) as u8;
            }
        }
    }
    out
}

fn prefs_path(app: &AppHandle) -> PathBuf {
    app.state::<Live>().profile.join(PREFS_FILE)
}

/// Everything the window shows. Worker thread (it may download the cover).
fn snapshot(app: &AppHandle) -> Value {
    let state = app.state::<Player>().current();
    let synced = app.state::<Lyrics>().current();
    let target = crate::lyrics::translation_target(&app.state::<Live>().get());
    let mut track = Value::Null;
    let (mut cover_data, mut backdrop, mut colors) = (Value::Null, Value::Null, Value::Null);
    let mut lines = Vec::new();
    let (mut source, mut estimated, mut translated) = (None, false, None);
    let mut facts = Value::Null;
    let (mut position, mut paused) = (0.0, true);
    if let Some(s) = &state {
        let key = track_key(&s.track);
        track = json!({
            "key": key,
            "title": s.track.title,
            "artist": s.track.artist,
            "album": s.track.album,
            "duration": s.track.duration,
        });
        position = s.position_now() * 1000.0;
        paused = s.paused;
        if let Some(url) = &s.track.artwork {
            (cover_data, backdrop, colors) = cover(url);
        }
        if let Some(synced) = synced.filter(|l| l.key == key) {
            source = Some(synced.source);
            estimated = synced.estimated;
            translated = synced.translated.and(target.clone());
            lines = synced
                .lines
                .iter()
                .map(|l| {
                    let words: Vec<Value> = l.words.iter().map(|(ms, w)| json!([ms, w])).collect();
                    json!({
                        "ms": l.ms,
                        "end": l.end,
                        "text": l.text,
                        "words": words,
                        "translation": l.translation,
                        "voice": l.voice,
                    })
                })
                .collect();
        }
        if let Some(f) = s.track.id.as_deref().and_then(|id| app.state::<crate::audio_facts::Store>().load(id)) {
            facts = json!({
                "bpm": f.bpm,
                "beat_offset_ms": f.beat_offset_ms,
                "envelope": f.envelope,
            });
        }
    }
    let prefs = std::fs::read(prefs_path(app))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .unwrap_or(Value::Null);
    json!({
        "strings": crate::i18n::strings(),
        "language": crate::i18n::language(),
        "track": track,
        "cover": cover_data,
        "backdrop": backdrop,
        "colors": colors,
        "lines": lines,
        "source": source,
        "estimated": estimated,
        "translated": translated,
        "position": position,
        "paused": paused,
        "facts": facts,
        "languages": crate::lyrics::TRANSLATION_LANGUAGES.iter().map(|(c, n)| json!([c, n])).collect::<Vec<_>>(),
        "fonts": crate::fonts::names(app),
        "prefs": prefs,
    })
}

#[tauri::command]
pub async fn share_get(webview: Webview, app: AppHandle) -> Result<Value, String> {
    guard(&webview)?;
    tauri::async_runtime::spawn_blocking(move || snapshot(&app)).await.map_err(|e| e.to_string())
}

/// Where the player is now, for the preview that follows it.
#[tauri::command]
pub fn share_position(webview: Webview, app: AppHandle) -> Result<Value, String> {
    guard(&webview)?;
    Ok(app.state::<Player>().current().map_or(
        Value::Null,
        |s| json!({ "key": track_key(&s.track), "position": s.position_now() * 1000.0, "paused": s.paused }),
    ))
}

/// The current lines in `lang`, one entry per line.
#[tauri::command]
pub async fn share_translate(webview: Webview, app: AppHandle, lang: String) -> Result<Vec<Option<String>>, String> {
    guard(&webview)?;
    tauri::async_runtime::spawn_blocking(move || crate::lyrics::translation_for(&app, &lang))
        .await
        .map_err(|e| e.to_string())?
}

/// An installed font's file.
#[tauri::command]
pub fn share_font(webview: Webview, app: AppHandle, name: String) -> Result<tauri::ipc::Response, String> {
    guard(&webview)?;
    crate::fonts::bytes(&app, &name).map(tauri::ipc::Response::new)
}

/// Saves the window's choices and styles.
#[tauri::command]
pub fn share_prefs(webview: Webview, app: AppHandle, prefs: Value) -> Result<(), String> {
    guard(&webview)?;
    let bytes = serde_json::to_vec(&prefs).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_PREFS_BYTES {
        return Err(t("Too many styles saved.").into());
    }
    std::fs::write(prefs_path(&app), bytes).map_err(|e| e.to_string())
}

fn raw_body<'a>(request: &'a Request<'_>) -> Result<&'a [u8], String> {
    match request.body() {
        InvokeBody::Raw(bytes) if !bytes.is_empty() && bytes.len() <= MAX_FILE_BYTES => Ok(bytes),
        _ => Err("expected a file".into()),
    }
}

fn header<'a>(request: &'a Request<'_>, name: &str) -> &'a str {
    request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default()
}

/// A PNG's size from its header.
fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" || &png[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(png[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(png[20..24].try_into().ok()?);
    (w > 0 && h > 0 && w <= MAX_PICTURE_SIDE && h <= MAX_PICTURE_SIDE).then_some((w, h))
}

/// Puts the picture (a PNG, opaque) on the clipboard.
#[tauri::command]
pub fn share_copy(webview: Webview, request: Request<'_>) -> Result<(), String> {
    guard(&webview)?;
    let png = raw_body(&request)?;
    let (w, h) = png_size(png).ok_or("not a picture")?;
    let pixels = artwork::cover(png, w, h).map_err(|e| e.to_string())?;
    // CF_DIB: a header and the rows bottom-up.
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: h as i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: w * h * 4,
        ..Default::default()
    };
    let mut dib = Vec::with_capacity(size_of::<BITMAPINFOHEADER>() + pixels.len());
    dib.extend_from_slice(unsafe {
        std::slice::from_raw_parts((&header as *const BITMAPINFOHEADER).cast::<u8>(), size_of::<BITMAPINFOHEADER>())
    });
    for row in pixels.chunks_exact(w as usize * 4).rev() {
        dib.extend_from_slice(row);
    }
    let owner = webview.window().hwnd().ok().map(|h| HWND(h.0));
    unsafe {
        OpenClipboard(owner).map_err(|e| e.to_string())?;
        let result = EmptyClipboard().map_err(|e| e.to_string()).and_then(|()| {
            const CF_DIB: u32 = 8;
            clipboard_set(CF_DIB, &dib)?;
            // Optional: apps that read it get the exact picture.
            let _ = clipboard_set(RegisterClipboardFormatW(w!("PNG")), png);
            Ok(())
        });
        let _ = CloseClipboard();
        result
    }
}

/// Puts `bytes` on the open clipboard as `format`.
unsafe fn clipboard_set(format: u32, bytes: &[u8]) -> Result<(), String> {
    unsafe {
        let memory: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| e.to_string())?;
        let target = GlobalLock(memory);
        if target.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err("out of memory".into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), target.cast(), bytes.len());
        let _ = GlobalUnlock(memory);
        // On success the clipboard owns the memory.
        if let Err(e) = SetClipboardData(format, Some(HANDLE(memory.0))) {
            let _ = GlobalFree(Some(memory));
            return Err(e.to_string());
        }
        Ok(())
    }
}

/// `encodeURIComponent`'s text back (invalid escapes are kept as they are).
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(a), Some(b)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((a * 16 + b) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A file name (no extension) safe on Windows: no reserved characters, at most 100 characters.
fn file_name(raw: &str) -> String {
    let clean: String =
        raw.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).take(100).collect();
    let clean = clean.trim().trim_end_matches('.').trim();
    if clean.is_empty() || crate::player::windows_reserved(clean) { "feathertune".into() } else { clean.to_owned() }
}

/// The MP4 of a video the window encoded: a little-endian u32 length, that many bytes of JSON
/// (`width`, `height`, `fps`, `avcc` in base64, `samples` as `[size, key]`), then the samples back to back.
fn mp4_of(body: &[u8]) -> Result<Vec<u8>, String> {
    let len = u32::from_le_bytes(body.get(..4).ok_or("short")?.try_into().map_err(|_| "short")?) as usize;
    let meta: Value = serde_json::from_slice(body.get(4..4 + len).ok_or("short")?).map_err(|e| e.to_string())?;
    let data = &body[4 + len..];
    let number = |key: &str| meta[key].as_u64().ok_or_else(|| format!("no {key}"));
    let avcc = base64::engine::general_purpose::STANDARD
        .decode(meta["avcc"].as_str().unwrap_or_default())
        .map_err(|e| e.to_string())?;
    let samples: Vec<mp4::Sample> = meta["samples"]
        .as_array()
        .ok_or("no samples")?
        .iter()
        .map(|s| {
            Ok(mp4::Sample { size: s[0].as_u64().ok_or("bad sample")? as u32, key: s[1].as_bool().unwrap_or(false) })
        })
        .collect::<Result<_, &str>>()?;
    let size = |n: u64| u16::try_from(n).ok().filter(|n| (2..=8192).contains(n)).ok_or("bad size");
    mp4::write(&mp4::Video {
        width: size(number("width")?)?,
        height: size(number("height")?)?,
        fps: number("fps")?.clamp(1, 120) as u32,
        avcc: &avcc,
        samples: &samples,
        data,
    })
}

/// Saves a file the window made to Downloads: `x-kind` is `png`, `gif` or `mp4` (see `mp4_of`), `x-name`
/// the name it suggests (URI-encoded). Gives the path.
#[tauri::command]
pub async fn share_save(webview: Webview, request: Request<'_>) -> Result<String, String> {
    guard(&webview)?;
    let body = raw_body(&request)?;
    let kind = header(&request, "x-kind");
    let bytes = match kind {
        "png" if png_size(body).is_some() => body.to_vec(),
        "gif" if body.starts_with(b"GIF89a") => body.to_vec(),
        "mp4" => mp4_of(body)?,
        _ => return Err("unknown file".into()),
    };
    let base = file_name(&percent_decode(header(&request, "x-name")));
    let dir = crate::settings_window::downloads()?;
    let mut file = dir.join(format!("{base}.{kind}"));
    let mut n = 2;
    while file.exists() {
        file = dir.join(format!("{base} ({n}).{kind}"));
        n += 1;
    }
    std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
    SAVED.lock().unwrap().push(file.clone());
    Ok(file.to_string_lossy().into_owned())
}

/// Shows a file saved by `share_save` in its folder.
#[tauri::command]
pub fn share_reveal(webview: Webview, app: AppHandle, path: String) -> Result<(), String> {
    guard(&webview)?;
    let file = SAVED.lock().unwrap().iter().find(|p| p.to_string_lossy() == path).cloned().ok_or("not allowed")?;
    app.opener().reveal_item_in_dir(&file).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_name("A/B - C: D?"), "A_B - C_ D_");
        assert_eq!(file_name(" ... "), "feathertune");
        assert_eq!(file_name("CON"), "feathertune");
        assert_eq!(file_name(&"x".repeat(300)).chars().count(), 100);
    }

    #[test]
    fn names_come_back_from_uri_encoding() {
        assert_eq!(percent_decode("Jo%C3%A3o%20-%20Can%C3%A7%C3%A3o"), "João - Canção");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }

    #[test]
    fn served_files_include_the_bundled_fonts() {
        assert!(file("/").is_some() && file("/render.js").is_some());
        assert_eq!(file("/fonts/ft-serif-italic.woff2").map(|f| f.0), Some("font/woff2"));
        assert!(file("/fonts/ft-poster.woff2").is_some());
        assert!(file("/fonts/nope.woff2").is_none() && file("/../Cargo.toml").is_none());
    }

    #[test]
    fn a_packed_video_becomes_an_mp4() {
        let meta = br#"{"width":1080,"height":1920,"fps":30,"avcc":"AWQAKv/hAAA=","samples":[[3,true],[2,false]]}"#;
        let mut body = (meta.len() as u32).to_le_bytes().to_vec();
        body.extend_from_slice(meta);
        body.extend_from_slice(&[1, 2, 3, 4, 5]);
        let file = mp4_of(&body).unwrap();
        assert_eq!(&file[4..8], b"ftyp");
        assert!(file.ends_with(&[1, 2, 3, 4, 5]));
        body.push(6);
        assert!(mp4_of(&body).is_err());
        assert!(mp4_of(&[1, 0]).is_err());
    }

    #[test]
    fn pictures_are_recognized() {
        let png = artwork::png(&[0u8, 0, 0, 255].repeat(4), 2, 2).unwrap();
        assert_eq!(png_size(&png), Some((2, 2)));
        assert_eq!(image_mime(&png), Some("image/png"));
        assert_eq!(image_mime(&[0xff, 0xd8, 0xff]), Some("image/jpeg"));
        assert_eq!(png_size(b"GIF89a"), None);
    }
}
