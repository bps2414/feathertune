// feathertune: the official web music player in a lean WebView2 window, with a tray icon.
// Usage: feathertune [--measure] [--hidden] [--mini-player] [start url on the player domain]
// --hidden starts in the tray (the autostart entry passes it). --mini-player starts with the mini
// player instead of the main window, or opens it in the running instance.
// The main window has no system frame: titlebar.rs draws the title bar and the site is a child
// webview (label `site`) below it.
// --measure prints the time until the player bar shows up and, every 10 s, the <video> time and
// login state, and the audio graph's state, so measure.ps1 can record them. The page can call four
// Tauri commands: `player_state` (player.rs) and `audio_facts` (audio_facts.rs), which only report
// data, `mix_open` (mixes.rs), which only opens the Mix tab, and `ext_call` (extension_api.rs), the
// imported extensions' calls (see capabilities/).
// Two more flags work only together with --measure (measure-plugins.ps1 uses them; nothing is written
// to config.toml): --plugins-off=<id,id,...|all> forces those plugins off in memory (unknown ids are
// reported and skipped), and --open=<lyrics-tab|desktop-lyrics|share-lyrics|mini-player|settings>
// (repeatable) opens that once the player bar shows, printing `opened=<x> ms=<t>`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod album_color;
mod ambient;
mod artwork;
mod audio;
mod audio_facts;
mod deck;
mod desktop_lyrics;
mod diag;
mod discord;
mod extension_api;
mod extensions;
mod fonts;
mod game_mode;
mod gfx;
mod i18n;
mod injections;
mod lastfm;
mod lyric_view;
mod lyrics;
mod memory;
mod miniplayer;
mod mixes;
mod mp4;
mod notify;
mod player;
mod plugins;
mod privacy;
mod profile_picker;
mod profiles;
mod remote;
mod settings;
mod settings_window;
mod share_lyrics;
mod shortcuts;
mod sleep_timer;
mod smtc;
mod splash;
mod stage;
mod stats;
mod taskbar;
mod titlebar;
mod traymenu;
mod updater;
mod wasm;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::WebviewBuilder;
use tauri::window::WindowBuilder;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, Url, Webview, WebviewUrl, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_window_state::StateFlags;

use crate::i18n::t;

const START_URL: &str = "https://music.youtube.com";
// wry's defaults (dropped once we pass our own args), Chromium's media keys and flyout entry (ours
// is in smtc.rs), and unused Edge/Chromium subsystems that consume memory or background CPU without
// affecting playback, sign-in, GPU rendering or ads. Keep every disabled feature in this single
// --disable-features: Chromium only honors the last one. DeviceBoundSessions /
// PersistDeviceBoundSessions: with them on, Google binds the sign-in to a short-lived cookie and
// restarts signed out; off keeps plain cookies. Do not add --enable-features, --disable-sync or
// --disable-default-apps: with any of them the WebView2 browser process starts outside this
// process's tree (its parent is explorer.exe), which hides it from measure.ps1. Keep
// WebRtcHideLocalIpsWithMdns on: off, WebRTC shows the page the local IP addresses.
const DISABLED_FEATURES: &[&str] = &[
    "msWebOOUI",
    "msPdfOOUI",
    "msSmartScreenProtection",
    "HardwareMediaKeyHandling",
    "MediaRouter",
    "DialMediaRouteProvider",
    "DeviceBoundSessions",
    "PersistDeviceBoundSessions",
    "Translate",
    "BackForwardCache",
    "AutofillServerCommunication",
    "GlobalMediaControls",
    "LiveCaption",
    "SpeechRecognition",
    "InterestFeedContentSuggestions",
    "MediaFeeds",
    "PreloadMediaEngagementData",
    "msEdgeDesignerUI",
    "msEdgeHubAppDesigner",
    "msUseSpellCheckCorrectionsCard",
    "msFloatyMode",
    "msAbydos",
];

const BAR_PROBE: &str = "(() => { const b = document.querySelector('ytmusic-player-bar'); \
    return !!b && b.getBoundingClientRect().height > 0 && !!b.querySelector('.title')?.textContent.trim() })()";
const STATUS_PROBE: &str = "(() => { const v = document.querySelector('video'); \
    return { time: v ? Math.round(v.currentTime) : null, paused: v ? v.paused : null, \
    loggedIn: window.ytcfg?.get?.('LOGGED_IN') ?? null } })()";

fn main() {
    let start = Instant::now();
    let mut measure = false;
    let mut hidden = false;
    let mut mini = false;
    let mut plugins_off: Vec<String> = Vec::new();
    let mut opens: Vec<String> = Vec::new();
    let mut url: Url = START_URL.parse().unwrap();
    for arg in std::env::args().skip(1) {
        if arg == "--measure" {
            measure = true;
        } else if arg == "--hidden" {
            hidden = true;
        } else if arg == "--mini-player" {
            mini = true;
        } else if let Some(ids) = arg.strip_prefix("--plugins-off=") {
            plugins_off.extend(ids.split(',').map(str::trim).filter(|id| !id.is_empty()).map(String::from));
        } else if let Some(what) = arg.strip_prefix("--open=") {
            opens.push(what.to_owned());
        } else if let Ok(u) = arg.parse::<Url>()
            && u.scheme() == "https"
            && u.host_str() == Some("music.youtube.com")
        {
            url = u;
        }
    }
    diag::start();
    smtc::set_app_id();
    let root = profiles::root();
    let existed = root.join("config.toml").exists();
    // Everything below belongs to the chosen profile (profiles.rs).
    let Some(opened) = profiles::choose(&root, &mut hidden, &mut mini, measure) else { return };
    let profile = opened.dir;
    let mut settings = settings::Settings::load(&profile);
    i18n::init(&settings.ui.language);
    if measure {
        settings.force_off(&plugins_off);
    } else {
        settings_window::note_version(&root, existed);
    }
    if opened.created {
        settings_window::show_account_first();
    }
    let args = browser_args(&settings.browser);
    let extensions = extensions::Extensions::load(&profile, &settings);
    let script = injections::script(&settings, extensions.running());
    let extension_scripts = extensions::page_scripts(extensions.running(), &settings);
    // The start screen (splash.rs) is for an interactive start; the window opens when it is done.
    let launcher = settings.plugin("launcher") && !hidden && !mini && !measure;

    // A measurement must not read or overwrite the saved window state: it needs the fixed 1280x800.
    let denylist: &[&str] = if measure { &["main", "settings"] } else { &["settings"] };
    let window_state = tauri_plugin_window_state::Builder::new()
        .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
        .with_denylist(denylist)
        .with_filename(profiles::window_state())
        .build();

    tauri::Builder::default()
        // Must be the first plugin: a second launch brings the first window back and exits.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // A second autostart launch (`--hidden`) must not pop the window up.
            if args.iter().any(|a| a == "--mini-player") {
                miniplayer::open(app);
            } else if !args.iter().any(|a| a == "--hidden") {
                show_main(app);
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(window_state)
        .plugin(tauri_plugin_autostart::Builder::new().arg("--hidden").build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(player::Player::new())
        .manage(injections::PageData::default())
        .manage(lyrics::Lyrics::default())
        .manage(audio_facts::Store::new(&profile))
        .manage(mixes::Mixes::new(&profile))
        .manage(settings::Live::new(profile.clone(), args.clone(), settings))
        .manage(extensions)
        .manage(extension_api::Storage::default())
        .manage(wasm::Wasm::default())
        // Only the settings window gets an answer from it (settings_window.rs).
        .register_uri_scheme_protocol(settings_window::SCHEME, settings_window::protocol)
        .invoke_handler(tauri::generate_handler![
            player::player_state,
            audio_facts::audio_facts,
            mixes::mix_open,
            extension_api::ext_call,
            settings_window::settings_get,
            settings_window::settings_set,
            settings_window::settings_action,
            settings_window::settings_stats,
            mixes::settings_mix,
            settings_window::settings_remote,
            settings_window::settings_extensions,
            settings_window::settings_fonts,
            settings_window::settings_profiles,
            settings_window::settings_update,
            share_lyrics::share_get,
            share_lyrics::share_position,
            share_lyrics::share_translate,
            share_lyrics::share_font,
            share_lyrics::share_prefs,
            share_lyrics::share_copy,
            share_lyrics::share_save,
            share_lyrics::share_reveal,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let launcher = launcher && splash::show(&handle, root.clone());
            if !launcher {
                std::thread::spawn(move || updater::cleanup(&root));
            }
            let window = WindowBuilder::new(app, "main")
                .title("feathertune")
                .inner_size(1280.0, 800.0)
                .min_inner_size(400.0, 300.0)
                .decorations(false)
                .visible(!hidden && !mini && !launcher)
                .build()?;
            let size = window.inner_size()?.to_logical::<f64>(window.scale_factor()?);
            let top = f64::from(titlebar::HEIGHT);
            let mut site = WebviewBuilder::new("site", WebviewUrl::External(url))
                .data_directory(profile.clone())
                .additional_browser_args(&args)
                .initialization_script(script);
            // Each extension after the built-in modules, in a script of its own (extensions.rs).
            for s in extension_scripts {
                site = site.initialization_script(s);
            }
            let site = window.add_child(
                site
                    // A page that (re)loaded lost the data Rust gave its modules; give it again once ready.
                    .on_page_load(|site, payload| match payload.event() {
                        tauri::webview::PageLoadEvent::Started => injections::mark_loading(),
                        tauri::webview::PageLoadEvent::Finished => {
                            if payload.url().host_str() == Some("music.youtube.com") {
                                injections::ensure_ready(&site);
                            }
                            splash::page_loaded(site.app_handle());
                        }
                    })
                    .on_navigation({
                        let handle = handle.clone();
                        move |url| allowed(url) || open_external(&handle, url)
                    })
                    .on_new_window(move |url, _| {
                        open_external(&handle, &url);
                        tauri::webview::NewWindowResponse::Deny
                    }),
                LogicalPosition::new(0.0, top),
                LogicalSize::new(size.width, (size.height - top).max(0.0)),
            )?;
            configure_site_webview(&site);
            titlebar::install(app.handle(), &window, &site)?;
            if app.state::<settings::Live>().plugin("taskbar_controls") {
                taskbar::install(app.handle(), &window);
            }
            if hidden || mini {
                set_hidden(app.handle(), true);
            }
            memory::start(app.handle());
            let live = app.state::<settings::Live>();
            if live.plugin("tracker_filter") {
                privacy::install(&site, &profile, measure);
            }
            wasm::start(app.handle());
            shortcuts::register(app.handle());
            notify::start(app.handle());
            if live.plugin("discord") {
                let client_id = live.get().discord.client_id.clone();
                discord::start(app.handle(), &client_id);
            }
            let lastfm = if live.plugin("lastfm") {
                let keys = live.get().lastfm.clone();
                lastfm::start(app.handle(), &keys, &profile)
            } else {
                None
            };
            if let Some(l) = &lastfm {
                app.manage(l.clone());
            }
            if live.plugin("album_color") {
                album_color::start(app.handle());
            }
            send_effects(app.handle());
            if live.plugin("ambient_mode") {
                ambient::start(app.handle());
            }
            let page_lyrics = live.plugin("synced_lyrics");
            if page_lyrics || live.plugin("desktop_lyrics") || live.plugin("share_lyrics") || live.plugin("stage") {
                lyrics::start(app.handle(), &profile, page_lyrics);
            }
            if live.plugin("immersive_lyrics") {
                lyrics::push_immersive(app.handle());
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    injections::send(&handle, "immersiveFont", &stage::theme_fonts());
                });
            }
            if page_lyrics && !live.get().lyrics.font.is_empty() {
                let handle = app.handle().clone();
                std::thread::spawn(move || fonts::push(&handle));
            }
            desktop_lyrics::start(app.handle());
            stage::start(app.handle());
            audio::start(app.handle());
            deck::start(app.handle());
            if live.plugin("listening_stats") {
                stats::start(app.handle(), &profile);
            }
            // Managed even when off: the settings window lists the paired phones. No socket until it is on.
            app.manage(remote::Remote::new(app.handle(), &profile));
            let handle = app.handle().clone();
            app.state::<remote::Remote>().on_change(move || settings_window::remote_changed(&handle));
            remote::apply(app.handle());
            tray(app.handle(), lastfm)?;
            if let Err(e) = smtc::start(app.handle(), &window) {
                eprintln!("media flyout unavailable: {e}");
            }
            if mini {
                miniplayer::open(app.handle());
            }
            // Shown with the window: here when it opens at once, else by show_main (after the start
            // screen, or when a hidden start is brought up).
            if !launcher && !hidden && !mini {
                settings_window::show_whats_new(app.handle());
            }
            if measure {
                log_player(app.handle(), start);
                measure_probes(site, start, opens.clone());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main"
                && let WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                set_hidden(window.app_handle(), true);
            }
        })
        .run(tauri::generate_context!())
        .expect("failed to run feathertune");
}

/// Tightens the site WebView2's settings, captures its browser process ID for tray memory trims,
/// and flushes deferred module state / starts splash probing on `DOMContentLoaded` rather than
/// waiting for every thumbnail and subresource in `load`.
fn configure_site_webview(site: &Webview) {
    use webview2_com::DOMContentLoadedEventHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_2, ICoreWebView2Settings6};
    use windows_core::Interface;

    let app = site.app_handle().clone();
    let _ = site.with_webview(move |wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else { return };
        let mut pid = 0u32;
        if core.BrowserProcessId(&mut pid).is_ok() {
            memory::set_browser_pid(pid);
        }
        if let Ok(settings) = core.Settings() {
            let _ = settings.SetIsStatusBarEnabled(false);
            let _ = settings.SetAreHostObjectsAllowed(false);
            if let Ok(s6) = settings.cast::<ICoreWebView2Settings6>() {
                let _ = s6.SetIsSwipeNavigationEnabled(false);
            }
        }
        if let Ok(w2) = core.cast::<ICoreWebView2_2>() {
            let handler = DOMContentLoadedEventHandler::create(Box::new(move |_, _| {
                if let Some(site) = app.get_webview("site") {
                    if site.url().is_ok_and(|u| u.host_str() == Some("music.youtube.com")) {
                        injections::ensure_ready(&site);
                    }
                    splash::page_loaded(&app);
                }
                Ok(())
            }));
            let mut token = 0;
            let _ = w2.add_DOMContentLoaded(&handler, &mut token);
        }
    });
}

/// The WebView2 command line: the single --disable-features, a 64 MB disk cache and autoplay.
fn browser_args(settings: &settings::Browser) -> String {
    let features: Vec<&str> = DISABLED_FEATURES.iter().copied().chain(settings.disabled_features()).collect();
    // Animations follow their plugin switches, not Windows' animation effects (which the page would
    // otherwise see as prefers-reduced-motion).
    format!(
        "--disable-features={} --disk-cache-size=67108864 \
         --autoplay-policy=no-user-gesture-required --force-prefers-no-reduced-motion",
        features.join(","),
    )
}

/// In-app navigation: the player domains and the sign-in domains. Everything else opens in the browser.
fn allowed(url: &Url) -> bool {
    if url.scheme() == "about" {
        return true;
    }
    let Some(host) = url.host_str().filter(|_| url.scheme() == "https") else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    if host == "youtube.com" || host.ends_with(".youtube.com") {
        return true;
    }
    let host = ["www.", "accounts.", "consent.", "gds."].iter().find_map(|p| host.strip_prefix(p)).unwrap_or(&host);
    // Sign-in domain and its country variants (.com.br, .co.uk).
    host.strip_prefix("google.").is_some_and(|tld| {
        let parts: Vec<&str> = tld.split('.').collect();
        parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_lowercase()))
            && match parts.as_slice() {
                [one] => (2..=3).contains(&one.len()),
                ["com" | "co" | "ne" | "or", cc] => cc.len() == 2,
                _ => false,
            }
    })
}

/// Opens http(s) links in the default browser. Always returns false (the webview does not navigate).
fn open_external(app: &AppHandle, url: &Url) -> bool {
    if matches!(url.scheme(), "http" | "https")
        && let Err(e) = app.opener().open_url(url.as_str(), None::<&str>)
    {
        eprintln!("could not open {url}: {e}");
    }
    false
}

/// The tray icon. Left click shows or hides the window; right click opens our themed menu
/// (traymenu.rs), or the native one when the `themed_tray_menu` plugin is off.
fn tray(app: &AppHandle, lastfm: Option<lastfm::LastFm>) -> tauri::Result<()> {
    let themed = app.state::<settings::Live>().plugin("themed_tray_menu");
    let mut builder = TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().expect("app icon"))
        .tooltip("feathertune")
        .show_menu_on_left_click(false);
    if !themed {
        builder = builder.menu(&native_menu(app, lastfm.as_ref())?).on_menu_event(|app, event| {
            tray_command(app, event.id.as_ref());
        });
    }
    builder
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::Click { button, button_state: MouseButtonState::Up, .. } = event {
                match button {
                    MouseButton::Left => toggle(tray.app_handle()),
                    MouseButton::Right if themed => traymenu::open(tray.app_handle()),
                    _ => {}
                }
            }
        })
        .build(app)?;
    Ok(())
}

/// The Windows menu, used when the themed one is off.
fn native_menu(app: &AppHandle, lastfm: Option<&lastfm::LastFm>) -> tauri::Result<Menu<tauri::Wry>> {
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        t("Start with Windows"),
        true,
        app.autolaunch().is_enabled().unwrap_or(false),
        None::<&str>,
    )?;
    // Without the keys in config.toml the item only says where they go.
    let lastfm_item = MenuItem::with_id(
        app,
        "lastfm",
        lastfm_label(lastfm.map(lastfm::LastFm::connected)),
        lastfm.is_some(),
        None::<&str>,
    )?;
    if let Some(lastfm) = lastfm {
        let item = lastfm_item.clone();
        lastfm.on_change(move |connected| {
            let _ = item.set_text(lastfm_label(Some(connected)));
        });
    }
    app.manage(AutostartItem(autostart.clone()));
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "toggle", t("Show / hide"), true, None::<&str>)?,
            &MenuItem::with_id(app, "play_pause", t("Play / pause"), true, None::<&str>)?,
            &MenuItem::with_id(app, "next", t("Next"), true, None::<&str>)?,
            &MenuItem::with_id(app, "mini_player", t("Mini player"), true, None::<&str>)?,
            &MenuItem::with_id(app, "desktop_lyrics", t("Floating lyrics"), true, None::<&str>)?,
            &MenuItem::with_id(app, "desktop_lyrics_lock", t("Lock / unlock floating lyrics"), true, None::<&str>)?,
            &MenuItem::with_id(app, "share_lyrics", t("Share lyrics..."), true, None::<&str>)?,
            &MenuItem::with_id(app, "share_song", t("Share song..."), true, None::<&str>)?,
            &MenuItem::with_id(app, "stage", t("Stage"), stage::available(), None::<&str>)?,
            &MenuItem::with_id(app, "reload", t("Reload page"), true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
        ],
    )?;
    // The sleep timer: this menu is built once, so its items are always there, greyed out while the timer
    // cannot be used (`sync_sleep_items` follows the plugin switches).
    let usable = sleep_timer::available(app);
    let mut items = Vec::new();
    for id in std::iter::once(sleep_timer::OFF_ID).chain(sleep_timer::ITEMS.iter().map(|&(id, _)| id)) {
        let item = CheckMenuItem::with_id(
            app,
            id,
            sleep_timer::label(id, false),
            usable,
            sleep_timer::checked(id),
            None::<&str>,
        )?;
        menu.append(&item)?;
        items.push((id, item));
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    app.manage(SleepItems(items));
    menu.append_items(&[
        &autostart,
        &lastfm_item,
        &MenuItem::with_id(app, "settings", t("Settings"), true, None::<&str>)?,
        &MenuItem::with_id(app, "switch_profile", t("Switch profile..."), true, None::<&str>)?,
        &PredefinedMenuItem::separator(app)?,
        &MenuItem::with_id(app, "quit", t("Quit"), true, None::<&str>)?,
    ])?;
    Ok(menu)
}

/// The native tray menu's sleep timer items.
struct SleepItems(Vec<(&'static str, CheckMenuItem<tauri::Wry>)>);

/// Marks the sleep timer set now in the native tray menu and greys its items out while the timer cannot be
/// used (the themed one reads both when it opens).
pub(crate) fn sync_sleep_items(app: &AppHandle) {
    if let Some(items) = app.try_state::<SleepItems>() {
        let usable = sleep_timer::available(app);
        for (id, item) in &items.0 {
            let _ = item.set_checked(sleep_timer::checked(id));
            let _ = item.set_enabled(usable);
        }
    }
}

/// What a tray menu item does (both menus use these ids).
pub(crate) fn tray_command(app: &AppHandle, id: &str) {
    match id {
        "toggle" => toggle(app),
        "previous" => player(app, "previous"),
        "play_pause" => player(app, "playPause"),
        "next" => player(app, "next"),
        "mini_player" => miniplayer::toggle(app),
        "desktop_lyrics" => desktop_lyrics::toggle(app),
        "desktop_lyrics_lock" => desktop_lyrics::set_locked(!desktop_lyrics::is_locked()),
        "share_lyrics" => share_lyrics::open(app),
        "share_song" => share_lyrics::open_song(app),
        "stage" => stage::open(app),
        "reload" => {
            if let Some(site) = app.get_webview("site") {
                let _ = site.eval("location.reload()");
            }
        }
        "settings" => settings_window::open(app),
        "switch_profile" => profiles::switch(app, None),
        "autostart" => {
            let manager = app.autolaunch();
            let on = !manager.is_enabled().unwrap_or(false);
            if let Err(e) = if on { manager.enable() } else { manager.disable() } {
                eprintln!("autostart change failed: {e}");
            }
            sync_autostart_item(app);
        }
        "lastfm" => {
            if let Some(lastfm) = app.try_state::<lastfm::LastFm>() {
                if lastfm.connected() { lastfm.disconnect() } else { lastfm.connect(app) }
            }
        }
        "quit" => {
            stats::flush(app);
            app.exit(0)
        }
        id if id.starts_with("sleep_") => sleep_timer::choose(app, id),
        _ => {}
    }
}

/// Gives the page the effects level (`[ui] effects`; the `core` module applies it, core/page.js).
pub(crate) fn send_effects(app: &AppHandle) {
    let mode = app.state::<settings::Live>().get().ui.effects().to_owned();
    injections::send(app, "perf", &serde_json::json!({ "mode": mode }));
}

/// `None`: the keys are not configured.
pub(crate) fn lastfm_label(connected: Option<bool>) -> &'static str {
    match connected {
        None => t("Last.fm: add the keys to config.toml"),
        Some(true) => t("Disconnect Last.fm"),
        Some(false) => t("Connect Last.fm"),
    }
}

/// The native tray menu's "Start with Windows" item, kept in step with the settings window.
struct AutostartItem(CheckMenuItem<tauri::Wry>);

pub(crate) fn sync_autostart_item(app: &AppHandle) {
    if let Some(item) = app.try_state::<AutostartItem>() {
        let _ = item.0.set_checked(app.autolaunch().is_enabled().unwrap_or(false));
    }
}

fn toggle(app: &AppHandle) {
    if splash::is_installing() {
        return;
    }
    let visible = app.get_window("main").is_some_and(|w| w.is_visible().unwrap_or(false));
    if !visible {
        splash::dismiss(app);
    }
    set_hidden(app, visible);
}

pub(crate) fn show_main(app: &AppHandle) {
    if splash::is_installing() {
        return;
    }
    splash::dismiss(app);
    set_hidden(app, false);
    settings_window::show_whats_new(app);
}

/// Runs a command of the `controls` injection (it clicks the player buttons).
pub(crate) fn player(app: &AppHandle, command: &str) {
    player_call(app, &format!("{command}()"));
}

/// Evaluates `call` on the `controls` injection; whether it was sent (the page may still refuse it, e.g. during an ad).
pub(crate) fn player_call(app: &AppHandle, call: &str) -> bool {
    app.get_webview("site").is_some_and(|site| site.eval(format!("window.__feathertune?.controls?.{call}")).is_ok())
}

/// The queue rows `playItem` may click (the `core` injection reports at most this many tracks).
const MAX_QUEUE_ROWS: usize = 200;

/// The `controls` calls with arguments below are built from validated values only, so nothing the remote sends
/// ever reaches the page as code.
fn seek_call(seconds: f64) -> Option<String> {
    (seconds.is_finite() && seconds >= 0.0).then(|| format!("seek({seconds})"))
}

fn volume_call(percent: f64) -> Option<String> {
    (0.0..=100.0).contains(&percent).then(|| format!("setVolume({percent})"))
}

/// `method` on queue row `index` of track `id` (`playItem`, `queueNext`, `queueRemove`).
fn row_call(method: &str, id: &str, index: usize) -> Option<String> {
    (player::valid_id(id) && index < MAX_QUEUE_ROWS).then(|| format!("{method}(\"{id}\",{index})"))
}

fn open_playlist_call(list: &str) -> Option<String> {
    player::valid_list(list).then(|| format!("openPlaylist(\"{list}\")"))
}

/// Seeks the track to `seconds` (finite, >= 0). Refused by the page during an ad.
pub(crate) fn player_seek(app: &AppHandle, seconds: f64) -> bool {
    seek_call(seconds).is_some_and(|call| player_call(app, &call))
}

/// Sets the player's volume to `percent` (0-100). Refused by the page during an ad.
pub(crate) fn player_set_volume(app: &AppHandle, percent: f64) -> bool {
    volume_call(percent).is_some_and(|call| player_call(app, &call))
}

/// Plays queue row `index` if its video id is `id`. Refused by the page during an ad.
pub(crate) fn player_play_item(app: &AppHandle, id: &str, index: usize) -> bool {
    row_call("playItem", id, index).is_some_and(|call| player_call(app, &call))
}

/// Moves queue row `index` (track `id`) right after the playing track. Refused by the page during an ad.
pub(crate) fn player_queue_next(app: &AppHandle, id: &str, index: usize) -> bool {
    row_call("queueNext", id, index).is_some_and(|call| player_call(app, &call))
}

/// Removes queue row `index` (track `id`) from the queue. Refused by the page during an ad.
pub(crate) fn player_queue_remove(app: &AppHandle, id: &str, index: usize) -> bool {
    row_call("queueRemove", id, index).is_some_and(|call| player_call(app, &call))
}

/// Plays playlist `list` (a `list=` id). Refused by the page during an ad.
pub(crate) fn player_open_playlist(app: &AppHandle, list: &str) -> bool {
    open_playlist_call(list).is_some_and(|call| player_call(app, &call))
}

static TRAY_HIDDEN: AtomicBool = AtomicBool::new(false);
static MINIMIZED: AtomicBool = AtomicBool::new(false);
static SITE_BACKGROUND: AtomicBool = AtomicBool::new(false);

/// Whether the main window is hidden in the tray or minimized on the taskbar.
pub(crate) fn is_background() -> bool {
    TRAY_HIDDEN.load(Ordering::Relaxed) || MINIMIZED.load(Ordering::Relaxed)
}

/// Applies the unified background state (`tray || minimized`) to WebView2 and visual/lookup modules.
fn sync_site_background(app: &AppHandle) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, ICoreWebView2_19,
    };
    use windows_core::Interface;

    let bg = is_background();
    if SITE_BACKGROUND.swap(bg, Ordering::Relaxed) == bg {
        return;
    }
    let Some(site) = app.get_webview("site") else { return };
    if bg {
        injections::set_hidden(app, true);
        ambient::set_hidden(app, true);
        album_color::set_background(app, true);
        lyrics::set_background(app, true);
        memory::set_background(app, true);
    }
    let _ = site.with_webview(move |wv| unsafe {
        let controller = wv.controller();
        let _ = controller.SetIsVisible(!bg);
        let level =
            if bg { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
        if let Ok(w19) = controller.CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_19>())
            && let Err(e) = w19.SetMemoryUsageTargetLevel(level)
        {
            eprintln!("SetMemoryUsageTargetLevel failed: {e}");
        }
    });
    if !bg {
        memory::set_background(app, false);
        injections::set_hidden(app, false);
        ambient::set_hidden(app, false);
        album_color::set_background(app, false);
        lyrics::set_background(app, false);
    }
    println!("{} memory {}", if bg { "hidden," } else { "shown," }, if bg { "Low" } else { "Normal" });
}

/// Called by titlebar.rs on `WM_SIZE` when the main window is minimized or restored on the taskbar.
pub(crate) fn set_minimized(app: &AppHandle, minimized: bool) {
    MINIMIZED.store(minimized, Ordering::Relaxed);
    sync_site_background(app);
}

/// Hidden: window off, WebView2 not visible and MemoryUsageTargetLevel=Low (page memory goes to
/// the page file and playback continues). Shown: back to visible and Normal, and the mini player
/// closes.
pub(crate) fn set_hidden(app: &AppHandle, hidden: bool) {
    let (Some(window), Some(site)) = (app.get_window("main"), app.get_webview("site")) else { return };
    if hidden {
        // The stage ends with the window shown (stage.rs); first, so the window leaves fullscreen visible.
        stage::close(app);
        // Leave site fullscreen synchronously before hide(), else WebView2's async exit fires later
        // and tao::set_fullscreen(false) pops the hidden window back up.
        if titlebar::is_fullscreen() {
            titlebar::set_fullscreen(&window, false);
        }
        // A page left in fullscreen would keep the window fullscreen (titlebar.rs) once it is back.
        let _ = site.eval("document.fullscreenElement && document.exitFullscreen()");
        let _ = window.hide();
        TRAY_HIDDEN.store(true, Ordering::Relaxed);
        sync_site_background(app);
        return;
    }

    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SW_SHOW, ShowWindow};

    // The window is created hidden (start screen, --hidden), and tao applies the maximize the
    // window state restores to a hidden window as a style bit only: shown, SW_MAXIMIZE then takes
    // it as already maximized and it comes up at its normal size, at times not at all. The first
    // time it shows, maximize it again for real (once visible: tao would hide it again otherwise).
    static FIRST_SHOW: AtomicBool = AtomicBool::new(true);
    let remaximize = FIRST_SHOW.swap(false, Ordering::Relaxed) && window.is_maximized().unwrap_or(false);
    miniplayer::close(app);
    TRAY_HIDDEN.store(false, Ordering::Relaxed);
    MINIMIZED.store(false, Ordering::Relaxed);
    let _ = window.show();
    let _ = window.unminimize();
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            if !IsWindowVisible(HWND(hwnd.0)).as_bool() {
                eprintln!("main window still hidden after show; showing it directly");
                let _ = ShowWindow(HWND(hwnd.0), SW_SHOW);
            }
        }
    }
    if remaximize {
        let _ = window.unmaximize();
        let _ = window.maximize();
    }
    let _ = window.set_focus();
    sync_site_background(app);
}

/// Evaluates a script on the main thread and hands its JSON result to `done`.
pub(crate) fn eval_with(webview: &Webview, js: &str, done: impl FnOnce(String) + Send + 'static) {
    use webview2_com::ExecuteScriptCompletedHandler;
    use windows_core::HSTRING;

    let js = HSTRING::from(js);
    let _ = webview.with_webview(move |wv| unsafe {
        if let Ok(core) = wv.controller().CoreWebView2() {
            let handler = ExecuteScriptCompletedHandler::create(Box::new(move |_, result| {
                done(result);
                Ok(())
            }));
            let _ = core.ExecuteScript(&js, &handler);
        }
    });
}

/// --measure: prints every player event with the time since startup.
fn log_player(app: &AppHandle, start: Instant) {
    let mut rx = app.state::<player::Player>().subscribe();
    std::thread::spawn(move || {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            match rx.blocking_recv() {
                Ok(player::Event::Progress(_)) | Err(RecvError::Lagged(_)) => {}
                Ok(event) => println!("{:>8}ms {event:?}", start.elapsed().as_millis()),
                Err(RecvError::Closed) => break,
            }
        }
    });
}

/// One step toward the Lyrics tab: opens the player page, then presses the tab. "done" once the
/// tab renderer shows the lyrics page.
const LYRICS_TAB_PROBE: &str = "(() => { \
    if (document.querySelector('ytmusic-tab-renderer[page-type=\"MUSIC_PAGE_TYPE_TRACK_LYRICS\"]')) return 'done'; \
    if (!document.querySelector('ytmusic-app-layout')?.hasAttribute('player-page-open')) { \
    document.querySelector('ytmusic-player-bar .toggle-player-page-button')?.click(); return 'opening' } \
    const tabs = [...document.querySelectorAll('ytmusic-player-page tp-yt-paper-tab')]; \
    const tab = tabs.find(t => /lyrics|letra/i.test(t.textContent)) ?? tabs[1]; \
    if (!tab) return 'waiting'; tab.click(); return 'clicked' })()";

/// What the page shows with the Lyrics tab open: the player page, the tab, our box and its lines.
const LYRICS_TAB_DETAIL: &str = "(() => ({ \
    playerPage: document.querySelector('ytmusic-app-layout')?.hasAttribute('player-page-open') ?? null, \
    tab: document.querySelector('ytmusic-tab-renderer#tab-renderer')?.getAttribute('page-type') ?? null, \
    box: !!document.getElementById('feathertune-lyrics'), \
    lines: document.querySelectorAll('#feathertune-lyrics .ft-line').length }))()";

/// --measure --open=<x>: opens `what` the way the tray (or the page) would.
fn open_for_measure(site: &Webview, what: &str, start: Instant) {
    let app = site.app_handle();
    let ok = match what {
        "lyrics-tab" => (0..40).any(|_| {
            let (tx, rx) = std::sync::mpsc::channel();
            eval_with(site, LYRICS_TAB_PROBE, move |r| {
                let _ = tx.send(r);
            });
            let done = rx.recv_timeout(Duration::from_secs(2)).is_ok_and(|r| r.contains("done"));
            if !done {
                std::thread::sleep(Duration::from_millis(500));
            }
            done
        }),
        "desktop-lyrics" | "share-lyrics" | "mini-player" | "settings" => {
            tray_command(app, &what.replace('-', "_"));
            true
        }
        _ => {
            println!("open: unknown target {what:?}, ignored");
            return;
        }
    };
    if ok {
        println!("opened={what} ms={}", start.elapsed().as_millis());
        if what == "lyrics-tab" {
            // What the page shows once the lines had time to arrive.
            std::thread::sleep(Duration::from_secs(3));
            eval_with(site, LYRICS_TAB_DETAIL, |r| println!("lyrics-tab {r}"));
        }
    } else {
        println!("opened={what} failed");
    }
}

fn measure_probes(site: Webview, start: Instant, opens: Vec<String>) {
    std::thread::spawn(move || {
        let found = Arc::new(AtomicBool::new(false));
        while !found.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(60) {
            let found = found.clone();
            eval_with(&site, BAR_PROBE, move |r| {
                if r == "true" && !found.swap(true, Ordering::Relaxed) {
                    println!("player_bar_ms={}", start.elapsed().as_millis());
                }
            });
            std::thread::sleep(Duration::from_millis(100));
        }
        if found.load(Ordering::Relaxed) {
            // Let the track start before opening anything.
            std::thread::sleep(Duration::from_secs(2));
            for what in &opens {
                open_for_measure(&site, what, start);
            }
        }
        loop {
            std::thread::sleep(Duration::from_secs(10));
            let t = start.elapsed().as_secs();
            eval_with(&site, STATUS_PROBE, move |r| println!("{t:>5}s {r}"));
            eval_with(&site, audio::PROBE, move |r| println!("{t:>5}s {}", r.trim_matches('"')));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seek_needs_a_finite_time_from_zero() {
        assert_eq!(seek_call(12.5).as_deref(), Some("seek(12.5)"));
        assert_eq!(seek_call(0.0).as_deref(), Some("seek(0)"));
        for bad in [-0.1, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(seek_call(bad), None, "{bad}");
        }
    }

    #[test]
    fn volume_is_0_to_100() {
        assert_eq!(volume_call(0.0).as_deref(), Some("setVolume(0)"));
        assert_eq!(volume_call(42.0).as_deref(), Some("setVolume(42)"));
        assert_eq!(volume_call(100.0).as_deref(), Some("setVolume(100)"));
        for bad in [-1.0, 100.5, f64::NAN, f64::INFINITY] {
            assert_eq!(volume_call(bad), None, "{bad}");
        }
    }

    #[test]
    fn row_calls_need_a_video_id_and_a_row_below_200() {
        assert_eq!(row_call("playItem", "dQw4w9WgXcQ", 0).as_deref(), Some(r#"playItem("dQw4w9WgXcQ",0)"#));
        assert!(row_call("playItem", "dQw4w9WgXcQ", 199).is_some());
        assert_eq!(row_call("playItem", "dQw4w9WgXcQ", 200), None);
        for bad in ["", "short", "dQw4w9WgXcQx", "dQw4w9WgXc\"", "dQw4w9WgXc;", "dQw4w9WgXc "] {
            assert_eq!(row_call("queueRemove", bad, 0), None, "{bad:?}");
        }
    }

    #[test]
    fn open_playlist_needs_a_list_id() {
        assert_eq!(open_playlist_call("PLx_1-2").as_deref(), Some(r#"openPlaylist("PLx_1-2")"#));
        for bad in ["", "a\"b", "../x", "a b", &"a".repeat(65)] {
            assert_eq!(open_playlist_call(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn allowed_navigation_restricts_google_tlds() {
        for ok in [
            "https://music.youtube.com/",
            "https://accounts.google.com/ServiceLogin",
            "https://accounts.google.com.br/",
            "https://www.google.co.uk/",
            "https://consent.google.de/",
        ] {
            assert!(allowed(&ok.parse().unwrap()), "{ok}");
        }
        for bad in [
            "http://music.youtube.com/",
            "http://accounts.google.com/",
            "https://google.abc.com/",
            "https://accounts.google.xyz.io/",
            "https://notgoogle.com/",
            "https://google.com.abcd/",
        ] {
            assert!(!allowed(&bad.parse().unwrap()), "{bad}");
        }
    }
}
