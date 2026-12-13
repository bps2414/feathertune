//! Settings, read from the profile's `config.toml` (`%LOCALAPPDATA%\feathertune`, outside the
//! repository, which is where the Last.fm keys and the Discord application id belong: never in code
//! or in Git). The settings window edits the same file through `write`, which keeps the user's
//! comments and layout.
//!
//! ```toml
//! [ui]
//! language = "auto"                # auto (Windows' language), en, pt-BR; applies after a restart
//! effects = "auto"                 # auto (lighter once the page sees this PC cannot keep up), full, light
//!
//! [plugins]                        # one switch per plugin (plugins.rs), all optional
//! tracker_filter = true            # extra rules go in privacy-list.txt in the profile
//!
//! [shortcuts]                      # "" turns one off; syntax: Ctrl+Alt+Space, Ctrl+Shift+Left, ...
//! play_pause = "Ctrl+Alt+Space"
//! next = "Ctrl+Alt+Right"
//! previous = "Ctrl+Alt+Left"
//! mini_player = ""
//! volume_up = ""                   # the player's volume, by 2% with precise_volume (else 5%)
//! volume_down = ""
//!
//! [discord]
//! client_id = ""                   # Rich Presence is off while empty
//!
//! [lastfm]
//! api_key = ""                     # both set: used instead of the keys built into a CI release
//! api_secret = ""
//!
//! [lyrics]
//! providers = ["betterlyrics", "unison", "lrcmux", "lrclib"]  # word-timed ones win, then this order
//! estimate_words = true            # word times for lines timed only as a whole
//! offset_ms = 0                    # moves the lyrics in time; positive: later
//! translate_to = "auto"            # a line-by-line translation: auto (Windows' language), off, pt, en, es...
//! font = ""                        # the Lyrics tab's font, from the profile's fonts folder; "": the site's
//! theme = "default"                # default, bloom, velvet, spark, turntable, sleeve
//! immersive_auto = false           # open the immersive view automatically on the Lyrics tab
//!
//! [stage]                          # the full-screen show over the lyrics (plugin `stage`)
//! translation = true               # the translation under each line, when the lyrics have one
//!
//! [taskbar]                        # the taskbar button (plugin `taskbar_controls`)
//! progress = true                  # show the track's progress on the taskbar button (yellow while paused)
//!
//! [audio]                          # the audio plugins (Audio tab); every effect is bypassed during ads
//! eq_preset = "flat"               # flat (out of the sound path), bass, vocal, treble, loudness, custom
//! eq_bands = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]  # custom: dB from -12 to 12, 31 Hz ... 16 kHz
//! compressor = "none"              # none (out of the sound path), soft, night, strong
//! effect = "none"                  # none (out of the sound path), or any of 8d, reverb, wide, karaoke,
//!                                  # mono, party, joined by commas: "party,reverb"
//! crossfade_ms = 6000              # 0 to 12000; 0: off
//! curve = "equal_power"            # linear, equal_power, s_curve, exponential
//! fade_in_ms = 1500                # 0 to 5000, into the next track
//! echo_out = false                 # an echo on the tail of the track that fades out
//! visualizer = "bars"              # bars, wave
//!
//! [remote]                         # the phone remote (Phone remote page)
//! port = 47652                     # TCP, 1024 to 65535; local network sources only
//! name = "feathertune"             # what paired phones call this PC (never the Windows name)
//!
//! [browser]                        # extra Chromium features to turn off, added to the built-in list
//! disable_features = []            # (see main.rs), e.g. ["Prerender2"]
//!
//! [extensions]                     # imported extensions (extensions.rs), off until turned on
//! "author.name" = true
//!
//! [extension_settings]             # their settings, checked against each manifest
//! "author.name" = { color = "#ff0055" }
//! ```

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use serde::Deserialize;

use crate::plugins::{self, PLUGINS};

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    pub ui: Ui,
    pub shortcuts: Shortcuts,
    pub discord: Discord,
    pub lastfm: LastFm,
    pub browser: Browser,
    pub lyrics: LyricsSettings,
    pub stage: StageSettings,
    pub taskbar: TaskbarSettings,
    pub audio: AudioSettings,
    pub remote: RemoteSettings,
    /// The whole file, for the plugin switches (`plugin`).
    #[serde(skip)]
    raw: toml::Table,
    /// Plugins forced off in memory by `--measure --plugins-off=...`; never written to the file.
    #[serde(skip)]
    forced_off: Vec<String>,
}

#[derive(Deserialize)]
#[serde(default)]
pub struct Ui {
    /// "auto" (Windows' language) or a tag of `i18n::LANGUAGES`.
    pub language: String,
    /// `EFFECTS`: the page's effects level (core/page.js); anything else is "auto".
    pub effects: String,
}

/// The effects levels: auto (lighter once the page sees this PC cannot keep up), full, light.
pub const EFFECTS: &[&str] = &["auto", "full", "light"];

impl Default for Ui {
    fn default() -> Self {
        Ui { language: "auto".into(), effects: "auto".into() }
    }
}

impl Ui {
    /// The effects level, "auto" for anything unknown.
    pub fn effects(&self) -> &str {
        if EFFECTS.contains(&self.effects.as_str()) { &self.effects } else { "auto" }
    }
}

#[derive(Deserialize)]
#[serde(default)]
pub struct Shortcuts {
    pub play_pause: String,
    pub next: String,
    pub previous: String,
    pub mini_player: String,
    pub volume_up: String,
    pub volume_down: String,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Shortcuts {
            play_pause: "Ctrl+Alt+Space".into(),
            next: "Ctrl+Alt+Right".into(),
            previous: "Ctrl+Alt+Left".into(),
            mini_player: String::new(),
            volume_up: String::new(),
            volume_down: String::new(),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Discord {
    pub client_id: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct LastFm {
    pub api_key: String,
    pub api_secret: String,
}

#[derive(Deserialize)]
#[serde(default)]
pub struct LyricsSettings {
    /// Source ids (`lyrics::PROVIDERS`); unknown ones are skipped.
    pub providers: Vec<String>,
    pub estimate_words: bool,
    pub offset_ms: i32,
    /// "auto" (Windows' language), "off" or a code of `lyrics::TRANSLATION_LANGUAGES`.
    pub translate_to: String,
    /// Show the source's romanization (Latin letters) under lines in other scripts.
    pub romanize: bool,
    /// The Lyrics tab's look: `LYRICS_SIZES`, `LYRICS_ALIGNS`, `LYRICS_GLOWS`.
    pub size: String,
    pub align: String,
    pub glow: String,
    /// Lay a duet out: the first singer's lines on the left, the others' on the right, a group's centered.
    pub duets: bool,
    /// The Lyrics tab's font: a font in the profile's `fonts` folder (fonts.rs), "" for the site's own.
    pub font: String,
    /// Visual theme of the immersive lyrics view and Lyrics tab: `LYRICS_THEMES`.
    pub theme: String,
    /// Open the immersive lyrics view automatically when switching to the Lyrics tab.
    pub immersive_auto: bool,
}

pub const LYRICS_SIZES: &[&str] = &["small", "medium", "large"];
pub const LYRICS_ALIGNS: &[&str] = &["left", "center", "right"];
pub const LYRICS_GLOWS: &[&str] = &["off", "normal", "strong"];
pub const LYRICS_THEMES: &[&str] = &["default", "bloom", "velvet", "spark", "turntable", "sleeve"];

impl Default for LyricsSettings {
    fn default() -> Self {
        LyricsSettings {
            providers: crate::lyrics::PROVIDERS.iter().map(|(id, _)| id.to_string()).collect(),
            estimate_words: true,
            offset_ms: 0,
            translate_to: "auto".into(),
            romanize: false,
            size: "medium".into(),
            align: "left".into(),
            glow: "normal".into(),
            duets: false,
            font: String::new(),
            theme: "default".into(),
            immersive_auto: false,
        }
    }
}

impl LyricsSettings {
    /// The lyrics theme, `"default"` for anything unknown.
    pub fn theme(&self) -> &str {
        if LYRICS_THEMES.contains(&self.theme.as_str()) { &self.theme } else { "default" }
    }
}

#[derive(Deserialize)]
#[serde(default)]
pub struct StageSettings {
    /// The translation under each line on the stage (subtitles), when the lyrics have one.
    pub translation: bool,
}

impl Default for StageSettings {
    fn default() -> Self {
        StageSettings { translation: true }
    }
}

#[derive(Deserialize)]
#[serde(default)]
pub struct TaskbarSettings {
    /// Show the track's progress on the taskbar button (yellow while paused).
    pub progress: bool,
}

impl Default for TaskbarSettings {
    fn default() -> Self {
        TaskbarSettings { progress: true }
    }
}

#[derive(Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    /// `audio::EQ_PRESETS` or "custom" (then `eq_bands`).
    pub eq_preset: String,
    /// The 10 custom gains in dB, 31 Hz to 16 kHz.
    pub eq_bands: Vec<f64>,
    /// `audio::COMPRESSORS`.
    pub compressor: String,
    /// `audio::EFFECTS`: a sound effect (plugin `sound_effects`).
    pub effect: String,
    /// Crossfade length, 0 to 12000 (0: off).
    pub crossfade_ms: u32,
    /// `audio::CURVES`.
    pub curve: String,
    /// The fade into the next track after a crossfade, 0 to 5000.
    pub fade_in_ms: u32,
    /// An echo on the tail of the track that fades out.
    pub echo_out: bool,
    /// `audio::VISUALIZERS`.
    pub visualizer: String,
}

impl Default for AudioSettings {
    fn default() -> Self {
        AudioSettings {
            eq_preset: "flat".into(),
            eq_bands: vec![0.0; 10],
            compressor: "none".into(),
            effect: "none".into(),
            crossfade_ms: 6000,
            curve: "equal_power".into(),
            fade_in_ms: 1500,
            echo_out: false,
            visualizer: "bars".into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(default)]
pub struct RemoteSettings {
    /// Below 1024: the default.
    pub port: u16,
    /// Invalid (empty, over 32 characters): the default.
    pub name: String,
}

impl Default for RemoteSettings {
    fn default() -> Self {
        RemoteSettings { port: crate::remote::DEFAULT_PORT, name: crate::remote::DEFAULT_NAME.into() }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Browser {
    pub disable_features: Vec<String>,
}

impl Browser {
    /// The names that are safe to put in the command line: Chromium feature names are plain
    /// identifiers, and anything else (a space, a comma, a quote) could smuggle in another flag.
    pub fn disabled_features(&self) -> impl Iterator<Item = &str> {
        self.disable_features.iter().map(|f| f.trim()).filter(|f| {
            let ok = valid_feature(f);
            if !ok {
                eprintln!("config.toml: ignoring invalid feature name {f:?}");
            }
            ok
        })
    }
}

pub fn valid_feature(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl Settings {
    /// Missing file: writes one with every plugin at its default and uses the defaults. A file that
    /// does not read or parse is reported, left untouched, and the defaults are used.
    pub fn load(profile: &Path) -> Settings {
        let path = profile.join("config.toml");
        match std::fs::read_to_string(&path) {
            Ok(text) => Settings::parse(&text).unwrap_or_else(|e| {
                eprintln!("config.toml is invalid, using defaults: {e}");
                Settings::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let _ = write_atomic(&path, default_file());
                Settings::default()
            }
            Err(e) => {
                eprintln!("could not read config.toml, using defaults: {e}");
                Settings::default()
            }
        }
    }

    pub fn parse(text: &str) -> Result<Settings, toml::de::Error> {
        let raw: toml::Table = toml::from_str(text)?;
        let mut settings: Settings = toml::Value::Table(raw.clone()).try_into()?;
        settings.raw = raw;
        Ok(settings)
    }

    /// Forces plugins off for this run only (`--plugins-off=a,b` or `all`). Unknown ids are reported
    /// and skipped.
    pub fn force_off(&mut self, ids: &[String]) {
        for id in ids {
            if id == "all" {
                self.forced_off.extend(PLUGINS.iter().map(|p| p.id.to_owned()));
                self.forced_off.push("extensions".into());
            } else if plugins::get(id).is_some() {
                self.forced_off.push(id.clone());
            } else {
                println!("plugins-off: unknown plugin {id:?}, ignored");
            }
        }
    }

    /// An extension's switch (`[extensions] "<id>"`): off unless set; `--plugins-off=all` turns every one off.
    pub fn extension(&self, id: &str) -> bool {
        !self.forced_off.iter().any(|f| f == "extensions")
            && self.raw.get("extensions").and_then(|t| t.get(id)).and_then(toml::Value::as_bool).unwrap_or(false)
    }

    /// An extension's stored settings (`[extension_settings] "<id>" = { ... }`), unchecked.
    pub fn extension_settings(&self, id: &str) -> toml::Table {
        self.raw
            .get("extension_settings")
            .and_then(|t| t.get(id))
            .and_then(toml::Value::as_table)
            .cloned()
            .unwrap_or_default()
    }

    /// The plugin's switch: `[plugins]`, then its old place, then its default. Unknown ids are off.
    pub fn plugin(&self, id: &str) -> bool {
        let Some(plugin) = plugins::get(id) else { return false };
        if self.forced_off.iter().any(|f| f == id) {
            return false;
        }
        let switch = |table: &str, key: &str| self.raw.get(table).and_then(|t| t.get(key)).and_then(|v| v.as_bool());
        switch("plugins", id)
            .or_else(|| plugin.legacy.and_then(|(table, key)| switch(table, key)))
            .unwrap_or(plugin.default_on)
    }
}

/// The first `config.toml`: every plugin with its description, at its default.
fn default_file() -> String {
    let mut text = String::from(
        "# feathertune settings. The settings window (title bar menu > Settings) edits this file and keeps\n\
         # your comments. Every key is optional; see the README for the full list.\n\n[plugins]\n",
    );
    for p in PLUGINS {
        text.push_str(&format!("# {}: {}\n{} = {}\n", p.name, p.description, p.id, p.default_on));
    }
    text
}

/// Writes `data` to a sibling temporary file first and renames it into `path` so a crash or power
/// loss never leaves a truncated file.
pub fn write_atomic(path: &Path, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{name}.{}.{seq}.tmp", std::process::id()));
    if let Err(e) = std::fs::write(&tmp, data.as_ref()) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// The settings shared by the running app and the settings window.
pub struct Live {
    pub profile: PathBuf,
    /// The WebView2 command line. Every webview of the app must use the same one (and the same
    /// profile) to share one browser process.
    pub browser_args: String,
    current: Mutex<Settings>,
    /// A change was saved that only applies after a restart.
    restart: AtomicBool,
}

impl Live {
    pub fn new(profile: PathBuf, browser_args: String, settings: Settings) -> Live {
        Live { profile, browser_args, current: Mutex::new(settings), restart: AtomicBool::new(false) }
    }

    pub fn get(&self) -> MutexGuard<'_, Settings> {
        self.current.lock().unwrap()
    }

    pub fn plugin(&self, id: &str) -> bool {
        self.get().plugin(id)
    }

    pub fn restart_needed(&self) -> bool {
        self.restart.load(Ordering::Relaxed)
    }

    /// Sets `[table] key = value` in `config.toml`, keeping everything else (comments included),
    /// removes `remove` (an old place of the same switch) and reloads the settings. A file that does
    /// not parse is not written.
    pub fn write(
        &self,
        table: &str,
        key: &str,
        value: toml_edit::Item,
        remove: Option<(&str, &str)>,
        restart: bool,
    ) -> Result<(), String> {
        let mut current = self.current.lock().unwrap();
        let path = self.profile.join("config.toml");
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(crate::i18n::tf("could not read config.toml: {}", &[&e.to_string()])),
        };
        let text = edit(&text, table, key, value, remove)?;
        let mut settings = Settings::parse(&text)
            .map_err(|e| crate::i18n::tf("the new config.toml would not parse: {}", &[&e.to_string()]))?;
        settings.forced_off = current.forced_off.clone();
        write_atomic(&path, &text)
            .map_err(|e| crate::i18n::tf("could not write config.toml: {}", &[&e.to_string()]))?;
        *current = settings;
        if restart {
            self.restart.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    /// Removes `id` from `[extensions]` and `[extension_settings]` in `config.toml` when uninstalled.
    pub fn clear_extension(&self, id: &str) -> Result<(), String> {
        let mut current = self.current.lock().unwrap();
        let path = self.profile.join("config.toml");
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(crate::i18n::tf("could not read config.toml: {}", &[&e.to_string()])),
        };
        let mut doc: toml_edit::DocumentMut =
            text.parse().map_err(|_| crate::i18n::t("config.toml has an error; fix it by hand first."))?;
        let mut touched = false;
        for table in ["extensions", "extension_settings"] {
            if let Some(t) = doc.get_mut(table).and_then(|i| i.as_table_like_mut())
                && t.remove(id).is_some()
            {
                touched = true;
            }
        }
        if !touched {
            return Ok(());
        }
        let text = doc.to_string();
        let mut settings = Settings::parse(&text)
            .map_err(|e| crate::i18n::tf("the new config.toml would not parse: {}", &[&e.to_string()]))?;
        settings.forced_off = current.forced_off.clone();
        write_atomic(&path, &text)
            .map_err(|e| crate::i18n::tf("could not write config.toml: {}", &[&e.to_string()]))?;
        *current = settings;
        Ok(())
    }
}

fn edit(
    text: &str,
    table: &str,
    key: &str,
    value: toml_edit::Item,
    remove: Option<(&str, &str)>,
) -> Result<String, String> {
    let mut doc = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| crate::i18n::tf("config.toml has an error; fix it by hand first: {}", &[&e.to_string()]))?;
    if let Some((t, k)) = remove
        && let Some(old) = doc.get_mut(t).and_then(|i| i.as_table_like_mut())
    {
        old.remove(k);
    }
    let section = doc.entry(table).or_insert_with(toml_edit::table);
    let Some(section) = section.as_table_like_mut() else {
        return Err(crate::i18n::tf("config.toml: `{}` is not a table", &[table]));
    };
    match section.get_mut(key) {
        // Keeps the comment that follows the old value on the same line.
        Some(toml_edit::Item::Value(old)) if value.is_value() => {
            let decor = old.decor().clone();
            *old = value.into_value().expect("checked");
            *old.decor_mut() = decor;
        }
        _ => {
            section.insert(key, value);
        }
    }
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_names_cannot_carry_flags() {
        let browser =
            Browser { disable_features: ["Good_1", "a b", "x,y", " ok ", "--evil", ""].map(String::from).to_vec() };
        assert_eq!(browser.disabled_features().collect::<Vec<_>>(), ["Good_1", "ok"]);
    }

    #[test]
    fn plugin_switch_falls_back_to_the_old_key_then_the_default() {
        let s = Settings::parse("[injections]\ncontrols = false\n[privacy]\ntracker_filter = false").unwrap();
        assert!(!s.plugin("controls"));
        assert!(!s.plugin("tracker_filter"));
        assert!(s.plugin("track_notifications"));
        assert!(!s.plugin("nonexistent"));
        let s = Settings::parse("[plugins]\ncontrols = true\n[injections]\ncontrols = false").unwrap();
        assert!(s.plugin("controls"));
    }

    #[test]
    fn edit_keeps_comments_and_moves_old_keys() {
        let text = "# mine\n[privacy]\ntracker_filter = true # keep?\n\n[shortcuts]\nnext = \"Ctrl+N\" # my key\n";
        let out = edit(text, "plugins", "tracker_filter", toml_edit::value(false), Some(("privacy", "tracker_filter")))
            .unwrap();
        let out = edit(&out, "shortcuts", "next", toml_edit::value("Ctrl+M"), None).unwrap();
        assert!(out.starts_with("# mine\n"));
        assert!(out.contains("next = \"Ctrl+M\" # my key"));
        assert!(!out.contains("[privacy]\ntracker_filter"));
        let s = Settings::parse(&out).unwrap();
        assert!(!s.plugin("tracker_filter"));
        assert_eq!(s.shortcuts.next, "Ctrl+M");
    }

    #[test]
    fn default_file_lists_every_plugin() {
        let s = Settings::parse(&default_file()).unwrap();
        for p in PLUGINS {
            assert_eq!(s.plugin(p.id), p.default_on, "{}", p.id);
        }
    }

    #[test]
    fn taskbar_progress_defaults_on_and_can_be_disabled() {
        let s = Settings::parse("").unwrap();
        assert!(s.taskbar.progress);
        let s = Settings::parse("[taskbar]\nprogress = false\n").unwrap();
        assert!(!s.taskbar.progress);
    }

    #[test]
    fn lyrics_theme_validates_and_falls_back_to_default() {
        let s = Settings::parse("").unwrap();
        assert_eq!(s.lyrics.theme(), "default");
        assert!(!s.lyrics.immersive_auto);
        for theme in LYRICS_THEMES {
            let s = Settings::parse(&format!("[lyrics]\ntheme = \"{theme}\"\nimmersive_auto = true\n")).unwrap();
            assert_eq!(s.lyrics.theme(), *theme);
            assert!(s.lyrics.immersive_auto);
        }
        let bad = Settings::parse("[lyrics]\ntheme = \"unknown_style\"\n").unwrap();
        assert_eq!(bad.lyrics.theme(), "default");
    }

    #[test]
    fn load_leaves_unreadable_config_untouched() {
        let dir = std::env::temp_dir().join(format!("feathertune-settings-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let invalid_utf8 = b"# \xff\xfe\n[plugins]\ncontrols = false\n";
        std::fs::write(&path, invalid_utf8).unwrap();
        let _ = Settings::load(&dir);
        assert_eq!(std::fs::read(&path).unwrap(), invalid_utf8);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
