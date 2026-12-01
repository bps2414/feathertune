//! Profiles: each one is a folder with everything of its own (the WebView2 data with the site's
//! sign-in, `config.toml`, lyrics, mixes, stats, extensions) plus its own credentials (Last.fm, phone
//! remote) and window position. One runs at a time; changing it restarts the app.
//!
//! - The original profile, `main`, stays in `root()` itself (also the install folder), so nothing moved
//!   when profiles came. The others are in `profiles\<id>\`. Renaming changes only the shown name.
//! - `profiles.toml` in the root has the list and what is asked before any profile is open: what to do
//!   at startup, the picker's effect (profile_picker.rs), the last one used.
//! - `next` is a note to the next start: the profile to open without asking (a restart, an update), or
//!   `?` to ask.
//! - This keeps data apart, not secret: anyone on the same Windows account can read every folder.
//! - A profile's own picture and banner are PNGs in its folder; a banner can also be one of `PRESETS`
//!   (compiled in). Without one, it is drawn from the profile's hue.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};
use windows::core::{PCWSTR, w};

use crate::i18n::{t, tf};
use crate::settings::{Settings, write_atomic};
use crate::{album_color, artwork, profile_picker};

pub const MAIN: &str = "main";
pub const MAX: usize = 8;
pub const EFFECTS: &[&str] = &["dither", "glass", "none"];
const FILE: &str = "profiles.toml";
const DIR: &str = "profiles";
/// `List::next`: show the picker.
const ASK: &str = "?";
/// Hues of the profiles without a banner, in the order they are given.
const HUES: &[u16] = &[256, 186, 24, 338, 142, 46, 210, 300];
const PHOTO: &str = "profile-photo.png";
const BANNER: &str = "profile-banner.png";
/// Stored sizes of the pictures (the settings page sends them already cropped and turned upright).
const PHOTO_SIDE: u32 = 256;
const BANNER_SIZE: (u32, u32) = (1520, 960);
const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;

/// Banners that come with the app: (id, name, JPEG). They are halftones already.
const PRESETS: &[(&str, &str, &[u8])] = &[
    ("temple", "Temple by the sea", include_bytes!("../banners/temple.jpg")),
    ("victory", "Winged Victory", include_bytes!("../banners/victory.jpg")),
    ("discus", "Discus thrower", include_bytes!("../banners/discus.jpg")),
    ("helmet", "Helmet", include_bytes!("../banners/helmet.jpg")),
];

#[derive(Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    /// Empty (only `main`, until renamed): the default name in the app's language.
    #[serde(default)]
    name: String,
    #[serde(default)]
    pub hue: u16,
    /// One of `PRESETS`, or empty: its own picture, or the one drawn from the hue.
    #[serde(default)]
    banner: String,
    /// Unix seconds; 0: never.
    #[serde(default)]
    pub last_used: u64,
}

impl Profile {
    pub fn title(&self) -> String {
        if self.name.is_empty() { t("Main profile").into() } else { self.name.clone() }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct List {
    /// "ask", "last" or a profile id.
    pub startup: String,
    /// `EFFECTS`.
    pub effect: String,
    pub last: String,
    next: String,
    /// The next start shows the window, whatever its arguments (they are the first start's).
    next_show: bool,
    /// Deleted profiles whose folder could not be removed yet.
    deleted: Vec<String>,
    pub profiles: Vec<Profile>,
}

impl Default for List {
    fn default() -> Self {
        List {
            startup: "ask".into(),
            effect: EFFECTS[0].into(),
            last: MAIN.into(),
            next: String::new(),
            next_show: false,
            deleted: Vec::new(),
            profiles: Vec::new(),
        }
    }
}

impl List {
    fn get(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut Profile> {
        self.profiles.iter_mut().find(|p| p.id == id)
    }

    /// Only what can be used: safe ids, each once, with `main` always there, and known values.
    fn checked(mut self) -> List {
        let mut seen: Vec<String> = Vec::new();
        self.profiles.retain(|p| {
            let keep = valid_id(&p.id) && !seen.contains(&p.id);
            seen.push(p.id.clone());
            keep
        });
        if self.get(MAIN).is_none() {
            self.profiles.insert(0, new_profile(MAIN, "", HUES[0]));
        }
        if self.get(&self.last).is_none() {
            self.last = MAIN.into();
        }
        if self.startup != "last" && self.get(&self.startup).is_none() {
            self.startup = "ask".into();
        }
        if !EFFECTS.contains(&self.effect.as_str()) {
            self.effect = EFFECTS[0].into();
        }
        let listed = |id: &str| self.profiles.iter().any(|p| p.id == id);
        self.deleted.retain(|id| valid_id(id) && !listed(id));
        self
    }
}

fn new_profile(id: &str, name: &str, hue: u16) -> Profile {
    Profile { id: id.into(), name: name.into(), hue, banner: String::new(), last_used: 0 }
}

/// What a start does.
#[derive(Debug, PartialEq)]
enum Start {
    Open(String),
    Ask,
}

/// `quiet`: nothing may be asked (in the tray, the mini player, a measurement). `force`: the picker was
/// asked for (Shift).
fn decide(list: &List, quiet: bool, force: bool) -> Start {
    if list.get(&list.next).is_some() {
        return Start::Open(list.next.clone());
    }
    if quiet {
        return Start::Open(list.last.clone());
    }
    if force || list.next == ASK {
        return Start::Ask;
    }
    match list.startup.as_str() {
        _ if list.profiles.len() == 1 => Start::Open(MAIN.into()),
        "ask" => Start::Ask,
        "last" => Start::Open(list.last.clone()),
        id => Start::Open(id.into()),
    }
}

/// The folder of the app's data: the main profile, and the install folder.
pub fn root() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into());
    base.join("feathertune")
}

/// Safe as a folder name, also from a hand-edited `profiles.toml`.
fn valid_id(id: &str) -> bool {
    (1..=16).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// The folder of the profile `id` (a valid id).
pub fn dir(root: &Path, id: &str) -> PathBuf {
    if id == MAIN { root.to_owned() } else { root.join(DIR).join(id) }
}

static CURRENT: OnceLock<String> = OnceLock::new();

/// The profile this process runs.
fn current() -> &'static str {
    CURRENT.get().map_or(MAIN, String::as_str)
}

/// The name of the credential `base` in the profile `id`: the main profile keeps the names from before
/// profiles. The uninstaller knows this form too (installer-hooks.nsh).
fn credential_of(base: &str, id: &str) -> String {
    if id == MAIN { base.into() } else { format!("{base}-{id}") }
}

/// The current profile's name of the credential `base`.
pub fn credential(base: &str) -> String {
    credential_of(base, current())
}

/// The window position's file name (tauri-plugin-window-state keeps it in the roaming app folder).
fn window_state_of(id: &str) -> String {
    if id == MAIN { ".window-state.json".into() } else { format!(".window-state-{id}.json") }
}

pub fn window_state() -> String {
    window_state_of(current())
}

fn load(root: &Path) -> List {
    let path = root.join(FILE);
    match std::fs::read_to_string(&path) {
        Ok(text) => match toml::from_str::<List>(&text) {
            Ok(list) => return list.checked(),
            Err(e) => {
                eprintln!("{FILE} is invalid, rebuilding the list: {e}");
                let _ = std::fs::copy(&path, root.join("profiles.toml.bad"));
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => eprintln!("could not read {FILE}: {e}"),
    }
    // Without the list, the folders say which profiles there are.
    let mut list = List::default();
    for entry in std::fs::read_dir(root.join(DIR)).into_iter().flatten().flatten() {
        let id = entry.file_name().to_string_lossy().into_owned();
        if valid_id(&id) && id != MAIN && entry.path().join("config.toml").exists() {
            let n = list.profiles.len() + 1;
            list.profiles.push(new_profile(&id, &tf("Profile {}", &[&(n + 1).to_string()]), HUES[n % HUES.len()]));
        }
    }
    list.checked()
}

/// Changes the list on disk.
fn edit<R>(root: &Path, f: impl FnOnce(&mut List) -> Result<R, String>) -> Result<R, String> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = load(root);
    let result = f(&mut list)?;
    let text = toml::to_string(&list).map_err(|e| e.to_string())?;
    write_atomic(&root.join(FILE), text).map_err(|e| format!("{FILE}: {e}"))?;
    Ok(result)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whole days since the profile was used; `None`: never.
pub fn days_ago(profile: &Profile) -> Option<u64> {
    (profile.last_used > 0).then(|| now().saturating_sub(profile.last_used) / 86_400)
}

/// How this start opens, after the picker when it is needed.
pub struct Opened {
    pub dir: PathBuf,
    /// Made in the picker just now: the settings open on Account, for its name and pictures.
    pub created: bool,
}

/// Picks the profile of this start and makes it the current one; `None`: the picker was closed, or is
/// already open in another process. Call it once, on the main thread, before any window. A change of
/// profile clears `hidden` and `mini`: the arguments are those of the first start.
pub fn choose(root: &Path, hidden: &mut bool, mini: &mut bool, measure: bool) -> Option<Opened> {
    let list = load(root);
    // The running instance gets this launch (tauri-plugin-single-instance): nothing to ask or write.
    // Its hidden window is there for as long as its lock is.
    if window_exists(w!("dev.feathertune.desktop-sic")) {
        let _ = CURRENT.set(list.last.clone());
        return Some(Opened { dir: dir(root, &list.last), created: false });
    }
    if window_exists(profile_picker::CLASS) {
        unsafe {
            if let Ok(open) = FindWindowW(profile_picker::CLASS, None) {
                let _ = SetForegroundWindow(open);
            }
        }
        return None;
    }
    if list.next_show && !measure {
        (*hidden, *mini) = (false, false);
    }
    let shift = unsafe { GetAsyncKeyState(i32::from(VK_SHIFT.0)) } < 0;
    let (id, created) = match decide(&list, *hidden || *mini || measure, shift) {
        Start::Open(id) => (id, false),
        Start::Ask => {
            crate::i18n::init(&Settings::load(&dir(root, &list.last)).ui.language);
            ask(root, &list)?
        }
    };
    let _ = CURRENT.set(id.clone());
    if !measure {
        let saved = edit(root, |l| {
            (l.next, l.next_show) = (String::new(), false);
            l.last = id.clone();
            if let Some(p) = l.get_mut(&id) {
                p.last_used = now();
            }
            Ok(())
        });
        if let Err(e) = saved {
            eprintln!("{e}");
        }
        let root = root.to_owned();
        std::thread::spawn(move || sweep(&root));
    }
    Some(Opened { dir: dir(root, &id), created })
}

fn window_exists(class: PCWSTR) -> bool {
    unsafe { FindWindowW(class, None) }.is_ok_and(|h| !h.is_invalid())
}

/// Shows the picker: the profile to open and whether it was made there. `None`: it was closed.
fn ask(root: &Path, list: &List) -> Option<(String, bool)> {
    let answer = match profile_picker::ask(root, list) {
        Ok(answer) => answer?,
        // No picker: the last profile, rather than no app.
        Err(e) => {
            eprintln!("profile picker unavailable: {e}");
            return Some((list.last.clone(), false));
        }
    };
    if answer.ask != (list.startup == "ask") {
        let _ = edit(root, |l| {
            l.startup = if answer.ask { "ask" } else { "last" }.into();
            Ok(())
        });
    }
    let Some(id) = answer.id else {
        return match create(root, "", None) {
            Ok(id) => Some((id, true)),
            Err(e) => {
                eprintln!("new profile: {e}");
                Some((list.last.clone(), false))
            }
        };
    };
    Some((id, false))
}

/// The next start opens this profile without asking (a restart, an update).
pub fn resume() {
    note(current(), false);
}

/// Restarts the app into the profile `id`, or into the picker.
pub fn switch(app: &AppHandle, id: Option<&str>) {
    note(id.unwrap_or(ASK), true);
    crate::stats::flush(app);
    app.request_restart();
}

fn note(next: &str, show: bool) {
    let result = edit(&root(), |l| {
        (l.next, l.next_show) = (next.into(), show);
        Ok(())
    });
    if let Err(e) = result {
        crate::diag::log("profiles", e);
    }
}

/// Whether there is another profile to change to.
pub fn several() -> bool {
    load(&root()).profiles.len() > 1
}

/// Makes a profile and returns its id. `copy_from`: the settings and fonts of that profile folder come
/// along; never what identifies someone (sign-in, Last.fm, history) nor extensions.
fn create(root: &Path, name: &str, copy_from: Option<&Path>) -> Result<String, String> {
    edit(root, |list| {
        if list.profiles.len() >= MAX {
            return Err(tf("at most {} profiles", &[&MAX.to_string()]));
        }
        let mut seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        let id = loop {
            let id = format!("{:012x}", seed & 0xffff_ffff_ffff);
            if list.get(&id).is_none() && !dir(root, &id).exists() {
                break id;
            }
            seed = seed.wrapping_add(1);
        };
        let to = dir(root, &id);
        std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        if let Some(from) = copy_from
            && let Err(e) = copy_settings(from, &to)
        {
            let _ = std::fs::remove_dir_all(&to);
            return Err(e);
        }
        let name = match name {
            "" => (list.profiles.len() + 1..)
                .map(|n| tf("Profile {}", &[&n.to_string()]))
                .find(|name| list.profiles.iter().all(|p| p.name != *name))
                .expect("endless"),
            name => name.into(),
        };
        let free = HUES.iter().find(|h| list.profiles.iter().all(|p| p.hue != **h));
        let hue = *free.unwrap_or(&HUES[0]);
        list.profiles.push(new_profile(&id, &name, hue));
        Ok(id)
    })
}

fn copy_settings(from: &Path, to: &Path) -> Result<(), String> {
    match std::fs::read_to_string(from.join("config.toml")) {
        Ok(text) => {
            write_atomic(&to.join("config.toml"), without_private(&text)?).map_err(|e| e.to_string())?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    let fonts = to.join("fonts");
    for entry in std::fs::read_dir(from.join("fonts")).into_iter().flatten().flatten() {
        if entry.path().is_file() {
            std::fs::create_dir_all(&fonts).map_err(|e| e.to_string())?;
            std::fs::copy(entry.path(), fonts.join(entry.file_name())).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// `config.toml` without the Last.fm keys and the extensions (their settings may hold tokens).
fn without_private(config: &str) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut =
        config.parse().map_err(|_| t("config.toml has an error; fix it by hand first."))?;
    for table in ["lastfm", "extensions", "extension_settings"] {
        doc.remove(table);
    }
    Ok(doc.to_string())
}

/// Removes a profile from the list, its credentials and its folder (what is in use goes at a next start).
fn delete(app: &AppHandle, root: &Path, id: &str) -> Result<(), String> {
    if id == MAIN || id == current() {
        return Err(t("This profile cannot be deleted.").into());
    }
    edit(root, |list| {
        list.get(id).ok_or("unknown profile")?;
        list.profiles.retain(|p| p.id != id);
        list.deleted.push(id.into());
        Ok(())
    })?;
    for base in [crate::lastfm::KEYRING_USER, crate::remote::KEYRING_USER] {
        let entry = keyring::Entry::new(crate::lastfm::KEYRING_SERVICE, &credential_of(base, id));
        if let Err(e) = entry.and_then(|e| e.delete_credential())
            && !matches!(e, keyring::Error::NoEntry)
        {
            crate::diag::log("profiles", format_args!("credential not removed: {e}"));
        }
    }
    if let Ok(config) = app.path().app_config_dir() {
        let _ = std::fs::remove_file(config.join(window_state_of(id)));
    }
    sweep(root);
    Ok(())
}

/// Removes the folders of the deleted profiles.
fn sweep(root: &Path) {
    let list = load(root);
    if list.deleted.is_empty() {
        return;
    }
    // `checked` left only valid ids that are not in the list, and the main profile always is in it.
    for id in &list.deleted {
        let _ = std::fs::remove_dir_all(dir(root, id));
    }
    let _ = edit(root, |l| {
        l.deleted.retain(|id| dir(root, id).exists());
        Ok(())
    });
}

/// A profile's banner, premultiplied BGRA.
pub struct Banner {
    pub pixels: Vec<u8>,
    /// The four colors it is dithered into, dark to light. `None`: it is a halftone already.
    pub ramp: Option<[u32; 4]>,
}

/// The banner of a profile at `w` × `h`. Worker thread.
pub fn banner(root: &Path, profile: &Profile, w: u32, h: u32) -> Banner {
    if let Some((id, _, jpeg)) = PRESETS.iter().find(|p| p.0 == profile.banner) {
        match artwork::cover(jpeg, w, h) {
            Ok(pixels) => return Banner { pixels, ramp: None },
            Err(e) => eprintln!("profile banner {id}: {e}"),
        }
    } else if let Ok(bytes) = std::fs::read(dir(root, &profile.id).join(BANNER)) {
        match artwork::cover(&bytes, w, h) {
            Ok(pixels) => {
                let ramp = artwork::ramp(&pixels);
                return Banner { pixels, ramp: Some(ramp) };
            }
            Err(e) => eprintln!("profile banner: {e}"),
        }
    }
    let ramp = album_color::hue_ramp(f32::from(profile.hue));
    Banner { pixels: dunes(profile.hue, &ramp, w, h), ramp: Some(ramp) }
}

/// The banner of a profile that has none: a light over dunes, in the colors of `ramp`.
fn dunes(hue: u16, ramp: &[u32; 4], w: u32, h: u32) -> Vec<u8> {
    let seed = f32::from(hue) / 18.0;
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let v = y as f32 / h as f32;
        for x in 0..w {
            let u = x as f32 / w as f32;
            let sun = ((u - 0.68) * 1.7).hypot(v - 0.3);
            let mut l = 0.62 * (-sun * sun * 14.0).exp() + 0.3 * (-sun * 1.9).exp();
            if sun < 0.13 {
                l += 0.35;
            }
            for k in [0.0f32, 1.0, 2.0, 3.0] {
                let wave =
                    0.07 * (u * (3.2 + k * 0.9) + seed + k * 1.9).sin() + 0.03 * (u * 9.0 + seed * 2.0 + k).sin();
                let ridge = 0.5 + k * 0.13 + wave;
                if v > ridge {
                    let slope = (1.0 - (v - ridge) * 7.0).max(0.0);
                    l = 0.5 * (1.0 - k * 0.2) * slope * (0.35 + 0.65 * (-(u - 0.66).abs() * 2.0).exp()) + 0.06;
                }
            }
            let l = l.clamp(0.0, 1.0) * 3.0;
            let i = (l as usize).min(2);
            let c = crate::gfx::lerp_color(ramp[i], ramp[i + 1], l - i as f32);
            out.extend([c as u8, (c >> 8) as u8, (c >> 16) as u8, 255]);
        }
    }
    out
}

/// The photo of a profile, `side` × `side`, premultiplied BGRA. Worker thread.
pub fn photo(root: &Path, id: &str, side: u32) -> Option<Vec<u8>> {
    let bytes = std::fs::read(dir(root, id).join(PHOTO)).ok()?;
    artwork::cover(&bytes, side, side).map_err(|e| eprintln!("profile photo: {e}")).ok()
}

/// The profile in use, as the title bar shows it.
pub struct Badge {
    pub name: String,
    /// Behind the initial, when there is no photo.
    pub color: u32,
    /// `side` × `side`, premultiplied BGRA.
    pub photo: Option<Vec<u8>>,
    pub side: u32,
}

impl Badge {
    pub fn initial(&self) -> String {
        self.name.chars().take(1).flat_map(char::to_uppercase).collect()
    }
}

/// The profile in use with its photo at `side` pixels. Worker thread.
pub fn badge(side: u32) -> Badge {
    let root = root();
    let list = load(&root);
    let (name, hue) = list.get(current()).map_or((String::new(), HUES[0]), |p| (p.title(), p.hue));
    let color = album_color::hue_ramp(f32::from(hue))[1];
    Badge { name, color, photo: photo(&root, current(), side), side }
}

/// Stores a picture of the profile in `dir`, decoded and written again as PNG.
fn set_image(dir: &Path, kind: &str, bytes: &[u8]) -> Result<(), String> {
    let (file, w, h) = match kind {
        "photo" => (PHOTO, PHOTO_SIDE, PHOTO_SIDE),
        "banner" => (BANNER, BANNER_SIZE.0, BANNER_SIZE.1),
        _ => return Err("unknown picture".into()),
    };
    let invalid = || t("That picture could not be read.").to_owned();
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(invalid());
    }
    let mut pixels = artwork::cover(bytes, w, h).map_err(|_| invalid())?;
    // The PNG is opaque: what is see-through lands on black.
    for px in pixels.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    let png = artwork::png(&pixels, w, h).map_err(|e| e.to_string())?;
    write_atomic(&dir.join(file), png).map_err(|e| e.to_string())
}

fn size(dir: &Path) -> u64 {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

fn data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", STANDARD.encode(png))
}

/// The built-in banners with a small picture, for the Account page.
fn presets() -> Value {
    static THUMBS: OnceLock<Vec<Option<String>>> = OnceLock::new();
    let thumbs = THUMBS.get_or_init(|| {
        let thumb = |jpeg: &[u8]| artwork::cover(jpeg, 190, 120).and_then(|p| artwork::png(&p, 190, 120));
        PRESETS.iter().map(|p| thumb(p.2).ok().map(|png| data_url(&png))).collect()
    });
    let all = PRESETS.iter().zip(thumbs);
    Value::Array(all.map(|((id, name, _), thumb)| json!({ "id": id, "name": t(name), "thumb": thumb })).collect())
}

/// What the Account page shows.
fn view(root: &Path) -> Value {
    let list = load(root);
    let me = list.get(current()).cloned().unwrap_or_else(|| new_profile(current(), "", HUES[0]));
    let dither = list.effect == "dither";
    // Dithered, it is a small grid the page scales up with square pixels.
    let grid = (BANNER_SIZE.0 / 6, BANNER_SIZE.1 / 6);
    let mut banner = banner(root, &me, grid.0, grid.1);
    let (mut w, mut h) = grid;
    match banner.ramp {
        Some(ramp) if dither => banner.pixels = artwork::dither(&banner.pixels, w as usize, &ramp),
        _ => {
            (w, h) = (BANNER_SIZE.0 / 2, BANNER_SIZE.1 / 2);
            banner = self::banner(root, &me, w, h);
        }
    }
    let profiles: Vec<Value> = list
        .profiles
        .iter()
        .map(|p| {
            let at = dir(root, &p.id);
            json!({
                "id": p.id,
                "name": p.title(),
                "hue": p.hue,
                "main": p.id == MAIN,
                "photo": std::fs::read(at.join(PHOTO)).ok().map(|b| data_url(&b)),
                // The main folder also has the app and the other profiles in it.
                "size": (p.id != MAIN).then(|| size(&at)),
            })
        })
        .collect();
    json!({
        "current": current(),
        "startup": list.startup,
        "effect": list.effect,
        "full": list.profiles.len() >= MAX,
        "banner": artwork::png(&banner.pixels, w, h).ok().map(|b| data_url(&b)),
        "preset": me.banner,
        "has_banner": !me.banner.is_empty() || dir(root, &me.id).join(BANNER).exists(),
        "presets": presets(),
        "profiles": profiles,
    })
}

/// The Account page's operations (`settings_window::settings_profiles`); returns what it shows. Worker
/// thread.
pub fn command(app: &AppHandle, op: &str, arg: &Value) -> Result<Value, String> {
    let root = root();
    let here = dir(&root, current());
    let field = |k: &str| arg.get(k).and_then(Value::as_str).ok_or_else(|| format!("expected {k}"));
    let name = || crate::remote::valid_name(field("name")?).ok_or_else(|| t("a name of 1 to 32 characters").to_owned());
    let change_me = |f: &dyn Fn(&mut Profile)| {
        edit(&root, |l| {
            f(l.get_mut(current()).ok_or("unknown profile")?);
            Ok(())
        })
    };
    match op {
        "get" => {}
        "rename" => {
            let name = name()?;
            change_me(&|me| me.name = name.clone())?;
        }
        "image" => {
            let kind = field("kind")?;
            let bytes = STANDARD.decode(field("data")?).map_err(|e| e.to_string())?;
            set_image(&here, kind, &bytes)?;
            if kind == "banner" {
                change_me(&|me| me.banner.clear())?;
            }
        }
        "preset" => {
            let id = field("id")?;
            if !PRESETS.iter().any(|p| p.0 == id) {
                return Err("unknown banner".into());
            }
            change_me(&|me| me.banner = id.into())?;
        }
        "image_clear" => {
            let file = match field("kind")? {
                "photo" => PHOTO,
                "banner" => BANNER,
                _ => return Err("unknown picture".into()),
            };
            match std::fs::remove_file(here.join(file)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
                _ => {}
            }
            if file == BANNER {
                change_me(&|me| me.banner.clear())?;
            }
        }
        "startup" => {
            let value = field("value")?;
            edit(&root, |l| {
                if !["ask", "last"].contains(&value) && l.get(value).is_none() {
                    return Err("unknown value".into());
                }
                l.startup = value.into();
                Ok(())
            })?;
        }
        "effect" => {
            let value = field("value")?;
            if !EFFECTS.contains(&value) {
                return Err("unknown value".into());
            }
            edit(&root, |l| {
                l.effect = value.into();
                Ok(())
            })?;
        }
        "create" => {
            let copy = arg.get("copy").and_then(Value::as_bool).ok_or("expected copy")?;
            create(&root, &name()?, copy.then_some(here.as_path()))?;
        }
        "switch" => {
            let id = field("id")?;
            load(&root).get(id).filter(|p| p.id != current()).ok_or("unknown profile")?;
            switch(app, Some(id));
            return Ok(Value::Null);
        }
        "delete" => delete(app, &root, field("id")?)?,
        _ => return Err("unknown operation".into()),
    }
    if matches!(op, "rename" | "image" | "image_clear") {
        crate::titlebar::load_profile();
    }
    Ok(view(&root))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(startup: &str) -> List {
        let profiles = vec![new_profile("b", "B", 0)];
        List { startup: startup.into(), last: "b".into(), profiles, ..List::default() }.checked()
    }

    fn open(id: &str) -> Start {
        Start::Open(id.into())
    }

    #[test]
    fn a_start_asks_only_when_it_should() {
        assert_eq!(decide(&List::default().checked(), false, false), open(MAIN));
        assert_eq!(decide(&List::default().checked(), false, true), Start::Ask);
        assert_eq!(decide(&list("ask"), false, false), Start::Ask);
        assert_eq!(decide(&list("last"), false, false), open("b"));
        assert_eq!(decide(&list(MAIN), false, false), open(MAIN));
        assert_eq!(decide(&list("last"), false, true), Start::Ask);
        // In the tray nothing is asked, not even with Shift down.
        assert_eq!(decide(&list("ask"), true, true), open("b"));
    }

    #[test]
    fn the_note_to_the_next_start_wins() {
        let mut l = list("ask");
        l.next = MAIN.into();
        assert_eq!(decide(&l, true, false), open(MAIN));
        l.next = ASK.into();
        l.startup = "last".into();
        assert_eq!(decide(&l, false, false), Start::Ask);
        l.next = "gone".into();
        assert_eq!(decide(&l, false, false), open("b"));
    }

    #[test]
    fn a_hand_edited_list_stays_safe() {
        let text = "startup = \"gone\"\nlast = \"gone\"\neffect = \"x\"\ndeleted = [\"main\", \"..\", \"old\"]\n\
                    [[profiles]]\nid = \"..\"\n[[profiles]]\nid = \"b\"\n[[profiles]]\nid = \"b\"\n";
        let l = toml::from_str::<List>(text).unwrap().checked();
        assert_eq!(l.profiles.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), [MAIN, "b"]);
        assert_eq!((l.startup.as_str(), l.last.as_str(), l.effect.as_str()), ("ask", MAIN, "dither"));
        assert_eq!(l.deleted, ["old"]);
        assert_eq!(toml::from_str::<List>(&toml::to_string(&l).unwrap()).unwrap().profiles.len(), 2);
    }

    #[test]
    fn the_main_profile_keeps_its_folder_and_names() {
        let root = Path::new("r");
        assert_eq!(dir(root, MAIN), root);
        assert_eq!(dir(root, "b"), root.join("profiles").join("b"));
        assert_eq!(credential_of("lastfm-session", MAIN), "lastfm-session");
        assert_eq!(credential_of("lastfm-session", "b"), "lastfm-session-b");
        assert_eq!(window_state_of(MAIN), ".window-state.json");
    }

    #[test]
    fn a_copy_leaves_private_settings_behind() {
        let config = "[plugins]\nlyrics = true\n[lastfm]\napi_key = \"k\"\n[extensions]\n\"a.b\" = true\n\
                      [extension_settings]\n\"a.b\" = { token = \"x\" }\n";
        let copy = without_private(config).unwrap();
        assert!(copy.contains("lyrics = true"));
        assert!(!copy.contains("api_key") && !copy.contains("a.b"));
    }

    #[test]
    fn created_profiles_are_listed_and_swept_once_deleted() {
        let root = std::env::temp_dir().join(format!("feathertune-profiles-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("config.toml"), "[ui]\nlanguage = \"en\"\n").unwrap();
        let a = create(&root, "A", Some(&root)).unwrap();
        let b = create(&root, "", None).unwrap();
        assert!(dir(&root, &a).join("config.toml").exists());
        assert!(!dir(&root, &b).join("config.toml").exists());
        edit(&root, |l| {
            l.profiles.retain(|p| p.id != a);
            l.deleted.push(a.clone());
            Ok(())
        })
        .unwrap();
        sweep(&root);
        assert!(!dir(&root, &a).exists() && dir(&root, &b).exists());
        assert!(root.join("config.toml").exists());
        let l = load(&root);
        assert!(l.deleted.is_empty());
        assert_eq!(l.profiles.len(), 2);
        for _ in l.profiles.len()..MAX {
            create(&root, "", None).unwrap();
        }
        assert!(create(&root, "", None).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_built_in_banners_decode() {
        for (id, _, jpeg) in PRESETS {
            assert_eq!(artwork::cover(jpeg, 38, 24).expect(id).len(), 38 * 24 * 4);
        }
    }
}
