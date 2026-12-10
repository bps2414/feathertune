fn main() {
    // Declares the app's commands, so each gets an `allow-<command>` permission and is denied unless a
    // capability grants it: `player_state`, `audio_facts` and `mix_open` to the site webview
    // (capabilities/player-bridge.json), the `settings_*` commands to the settings window only
    // (capabilities/settings-window.json), the `share_*` commands to the share window only
    // (capabilities/share-window.json).
    let manifest = tauri_build::AppManifest::new().commands(&[
        "player_state",
        "audio_facts",
        "mix_open",
        "ext_call",
        "settings_get",
        "settings_set",
        "settings_action",
        "settings_stats",
        "settings_mix",
        "settings_remote",
        "settings_extensions",
        "settings_fonts",
        "settings_profiles",
        "settings_update",
        "share_get",
        "share_position",
        "share_translate",
        "share_font",
        "share_prefs",
        "share_copy",
        "share_save",
        "share_reveal",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)).expect("tauri-build failed");
}
