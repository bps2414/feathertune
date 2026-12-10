//! Plugins: every optional feature of the app (a page injection, a Rust integration, or both) is
//! declared here with an id, a name, a description, its measured cost and a default. The switch is
//! `[plugins] <id> = true/false` in the profile's `config.toml`; the settings window lists every
//! entry of `PLUGINS` with its switch. Plugins are compiled in: nothing is loaded from a DLL or
//! downloaded. Plugins made by others are imported extensions instead (extensions.rs).
//!
//! To add one: add an entry here, then check `Settings::plugin("<id>")` where the feature starts
//! (and, for a page module, set `plugin` in `injections::INJECTIONS`).

pub struct Plugin {
    pub id: &'static str,
    pub name: &'static str,
    /// One short line, shown next to the switch; `description` is behind its details button.
    pub summary: &'static str,
    pub description: &'static str,
    /// What it costs, from the measurements in docs/DESIGN.md.
    pub cost: &'static str,
    pub default_on: bool,
    /// The switch takes effect at once; otherwise on the next start.
    pub live: bool,
    /// Where the switch lived before the `[plugins]` table (`table`, `key`). Still read when
    /// `[plugins]` does not name the plugin, and removed when the settings window writes it.
    pub legacy: Option<(&'static str, &'static str)>,
}

pub const PLUGINS: &[Plugin] = &[
    Plugin {
        id: "launcher",
        name: "Launcher",
        summary: "A start screen that installs updates when the app opens.",
        description: "A start screen that says what the app is doing while it opens. It checks for a newer \
                      release and installs it (the app restarts), then shows the window once the player has \
                      loaded. Without it the window opens at once and nothing is checked.",
        cost: "Not measurable here (off under --measure; its row, +2.7 points of CPU and -5 MB private, is the noise of \
               the method). One small request to GitHub at each start.",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "controls",
        name: "Player controls",
        summary: "Lets the tray, media keys and mini player control playback.",
        description: "Page module that presses the player's buttons for the tray, media keys, shortcuts and the \
                      mini player. Without it those only show the track.",
        cost: "Inside the noise: +2.0 points of CPU and -3 MB private against off (3 runs).",
        default_on: true,
        live: false,
        legacy: Some(("injections", "controls")),
    },
    Plugin {
        id: "tracker_filter",
        name: "Tracker filter",
        summary: "Blocks analytics and session recording (never ads).",
        description: "Blocks third-party analytics and session-recording requests (privacy lists only, never ads).",
        cost: "Saves memory: -8 MB private and -8 MB WS against off (3 runs); CPU inside the noise.",
        default_on: true,
        live: false,
        legacy: Some(("privacy", "tracker_filter")),
    },
    Plugin {
        id: "track_notifications",
        name: "Track notifications",
        summary: "A notification on each new track while the window is hidden.",
        description: "A notification when the track changes while the window is hidden.",
        cost: "Inside the noise: +0.2 points of CPU and -3 MB private against off (3 runs).",
        default_on: true,
        live: true,
        legacy: Some(("notifications", "track_change")),
    },
    Plugin {
        id: "global_shortcuts",
        name: "Global shortcuts",
        summary: "Control the player from any app with the keys below.",
        description: "Play/pause, next, previous and the mini player from anywhere (keys below).",
        cost: "Inside the noise: +0.8 points of CPU and -4 MB private against off (3 runs).",
        default_on: true,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "discord",
        name: "Discord Rich Presence",
        summary: "Shows what you play on your Discord profile.",
        description: "Shows the track on Discord with its artwork, links and a time bar. Release builds carry an application id; others need yours below.",
        cost: "Inside the noise (3 runs), but the profile had no application id, so nothing ran: one idle thread, a \
               local message to Discord per track (not measured with an id).",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "lastfm",
        name: "Last.fm scrobbling",
        summary: "Records what you play on your Last.fm account.",
        description: "Now playing and scrobbles on Last.fm. Connect your account below.",
        cost: "Inside the noise (3 runs), but the profile had no keys or account, so nothing ran: one idle thread, two \
               small HTTPS requests per track (not measured connected).",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "mini_player",
        name: "Mini player",
        summary: "A small always-on-top player.",
        description: "A small always-on-top window with the artwork and the controls; opening it hides the main \
                      window. Its lyrics button adds the current line of the synced lyrics and the next one (when \
                      Synced, Floating or Share lyrics is on).",
        cost: "Closed: inside the noise (+2.6 points of CPU, -2 MB private against off, 3 runs). Open, main window \
               hidden: 4.5% CPU, 518 MB private, 227 MB WS, the same as the tray.",
        default_on: true,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "themed_tray_menu",
        name: "Themed tray menu",
        summary: "The tray menu in the app's look, with the track on top.",
        description: "The tray icon's right-click menu in the app's look, with the track and its controls on \
                      top. Off: the Windows menu, which screen readers read as a menu.",
        cost: "Inside the noise while closed: -2.2 points of CPU and -4 MB private against off (3 runs); a small \
               window while open.",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "taskbar_controls",
        name: "Taskbar controls",
        summary: "Player buttons and the track's progress on the taskbar.",
        description: "Previous, play/pause and next on the window's taskbar thumbnail, and the track's progress \
                      on its taskbar button (yellow while paused).",
        cost: "Inside the noise: +1.5 points of CPU and +1 MB private against off (3 runs); a progress update every \
               1 to 5 s while a track plays and the window is shown.",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "desktop_lyrics",
        name: "Floating lyrics",
        summary: "The line being sung, over the desktop.",
        description: "The current line of the synced lyrics (and the next one) over the desktop, in a window that \
                      clicks pass through. Open it from the tray or below; unlock it in the tray to move it. \
                      Uses the same lyrics sources as Synced lyrics, even with that one off.",
        cost: "Closed: inside the noise (+3.4 points of CPU, +1 MB private against off, 3 runs). Open: 5.6% CPU and \
               519 MB private (+10 MB against base; the CPU is not comparable with base, see docs/DESIGN.md).",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "stage",
        name: "Stage",
        summary: "A full-screen show over the lyrics.",
        description: "The synced lyrics as a directed full-screen show: an opening, close-ups, editorial type, the \
                      chorus, instrumental breaks and credits, cut on the beat and colored by the cover. Open it \
                      from the title bar or the tray; Esc leaves. It steps aside at once while an ad plays.",
        cost: "Not measured yet. Closed, only the lyrics lookup it shares with Synced lyrics; open, one animation \
               timer while the track plays.",
        // Experimental: off until it is reliable; its title bar button shows after a restart with it on.
        default_on: false,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "listening_stats",
        name: "Listening stats",
        summary: "Keeps a history of what you play, on this PC only.",
        description: "Keeps a history of what you play (only on this PC, in the profile) and shows it in the \
                      Stats tab: listening time, top artists, tracks and albums, when you listen and streaks.",
        cost: "Inside the noise: 0.0 points of CPU and -2 MB private against off (3 runs); one idle thread and one \
               line appended to a file per track.",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "share_lyrics",
        name: "Share",
        summary: "Turns the song, its lines or a sung part into a picture or a video to share.",
        description: "An editor for the track playing: the song alone (its cover on a gradient of its colors), \
                      any lines of the synced lyrics, or a video of a run of lines animated word by word (MP4 or \
                      GIF, with no sound: add the music where you post it). Templates, formats for stories and \
                      posts, fonts, colors, a translation into any language, effects and saved styles. Copy it or \
                      save it to Downloads. Open it from the title bar, the tray or below. Uses the same lyrics \
                      sources as Synced lyrics, even with that one off.",
        cost: "Closed: inside the noise (-0.2 points of CPU, +1 MB private against off, 3 runs; measured with the \
               earlier native window, which this one replaced). Open: not measured yet (a page of its own while \
               open, like the settings window; drawn only on change, a video preview only while playing).",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "animated_title_bar",
        name: "Animated title bar",
        summary: "The title bar's colors drift slowly.",
        description: "The colors of the title bar drift slowly. Pauses while the window is hidden, minimized or \
                      in the background.",
        cost: "Inside the noise: +3.8 points of CPU and +1 MB private against off (3 runs, at 30 frames a second); the \
               32 px strip now repaints 20 times a second while the window is in front (30 while a theme flows in).",
        default_on: true,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "album_color",
        name: "Album color",
        summary: "Colors the app with the current cover.",
        description: "Colors the title bar, the mini player and the site's player with the colors of the current \
                      cover. Taken once per track; text stays readable.",
        cost: "Inside the noise: +2.6 points of CPU and +1 MB private against off (3 runs).",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "synced_lyrics",
        name: "Synced lyrics",
        summary: "Lyrics that light up in time with the song.",
        description: "Shows time-synced lyrics in the site's Lyrics tab, from four open sources (below), with \
                      the current line and word highlighted; sources timed word by word win, and word times are \
                      estimated when none has them. Lines cross-fade and the list scrolls slowly in time with \
                      the song while it plays and the window is in front. A few requests per new track, at \
                      once, cached on disk; when no source has any, the site's own lyrics stay.",
        cost: "Tab closed: inside the noise (+3.8 points of CPU, -1 MB private against off, 3 runs). Lyrics tab open: \
               the largest cost measured, 55% CPU against 11% with the plugin off (+44 points), +338 MB private and \
               +330 MB WS.",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "lyrics_translation",
        name: "Lyrics translation",
        summary: "A translation under each line.",
        description: "A translation under each synced line (the line itself still lights word by word), in the \
                      language chosen below: the source's own when it has one, else Unison's machine translation \
                      made for lyrics (the lines' text is sent, nothing else). Lines already in that language get \
                      none. Also on the floating lyrics and the mini player. One request per new track, cached \
                      on disk.",
        cost: "Not measured yet.",
        default_on: true,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "lyric_effects",
        name: "Lyric effects",
        summary: "Dots that fill up during instrumental breaks.",
        description: "In the Lyrics tab: dots that fill up during the intro and instrumental breaks.",
        cost: "Not measured yet. The dots are transform and opacity animations the compositor runs, only while \
               a break is lit.",
        default_on: true,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "immersive_lyrics",
        name: "Immersive lyrics",
        summary: "Clean cover-and-lyrics view with themes and full screen.",
        description: "Hides the sidebar, search bar and extra tabs to show only the album art, the synced lyrics \
                      and the player bar, with six visual themes and full screen. Opens from the button in the \
                      player bar, I or F; Esc leaves. The bar hides while the mouse rests. Steps aside at once while \
                      an ad plays.",
        cost: "Not measured yet. Layout and themes run on the compositor; the Turntable spin and Bloom's lights pause \
               while paused, hidden, minimized or in the background, and with light effects.",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "ambient_mode",
        name: "Ambient mode",
        summary: "A soft glow of the cover behind the player.",
        description: "A blurred, glowing copy of the cover behind the site. It drifts slowly; paused while the \
                      window is hidden or minimized.",
        cost: "+56 MB private and +8 MB WS against off, and +4.3 points of CPU (3 runs).",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "navigation",
        name: "Back and forward",
        summary: "Back and forward buttons on the title bar.",
        description: "Back and forward buttons on the title bar, dimmed when there is nowhere to go. They use the \
                      browser's own history (Alt+Left and Alt+Right work too).",
        cost: "Inside the noise: +0.3 points of CPU and -4 MB private against off (3 runs).",
        default_on: true,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "song_mode",
        name: "Song mode",
        summary: "Plays the song instead of the video when there are both.",
        description: "When a track comes in both a song and a video version, picks the song one (the site's own \
                      Song / Video switch), so the video is not decoded. Choosing Video yourself holds until the \
                      next track.",
        cost: "Inside the noise: +1.6 points of CPU and +1 MB private against off (3 runs); the saving while a track \
               with a video plays as the song is not measured.",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "precise_volume",
        name: "Precise volume",
        summary: "The mouse wheel over the player changes the volume in 2% steps.",
        description: "The mouse wheel over the player bar or the expanded player changes the volume by 2% (10% \
                      with Shift), with a small percentage that fades. Optional global keys under Shortcuts.",
        cost: "Inside the noise: -0.4 points of CPU and -2 MB private against off (3 runs).",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "skip_disliked",
        name: "Skip disliked tracks",
        summary: "Skips tracks you marked with a dislike.",
        description: "Skips a track that starts already marked with the site's dislike. Never during an ad, at \
                      most one skip per track and five in a row.",
        cost: "Inside the noise: +1.1 points of CPU and -4 MB private against off (3 runs).",
        default_on: true,
        live: false,
        legacy: None,
    },
    Plugin {
        id: "equalizer",
        name: "Equalizer",
        summary: "Ten bands, with presets.",
        description: "A 10-band equalizer with presets (Audio tab), on the page's own audio and only on this PC. \
                      Flat (the default) leaves it out of the sound path. Every audio effect is bypassed while an \
                      ad plays.",
        cost: "Inside the noise with flat bands: +3.9 points of CPU and -3 MB private against off (3 runs); the \
               Web Audio graph is shared by every audio plugin and bands that are not flat are not measured.",
        default_on: true,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "compressor",
        name: "Compressor",
        summary: "Evens out loud and quiet parts.",
        description: "Evens out loud and quiet parts (soft, night or strong; Audio tab). \"None\" (the default) \
                      leaves it out of the sound path. Bypassed while an ad plays.",
        cost: "Inside the noise: +1.2 points of CPU and -5 MB private against off (3 runs).",
        default_on: true,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "sound_effects",
        name: "Sound effects",
        summary: "8D, reverb, party in the next room, wide stereo, karaoke or mono, alone or together.",
        description: "Effects on the page's own audio (Audio tab), one or several at once: 8D (the sound circles \
                      around you), reverb (a hall), party in the next room (muffled through a wall, like from the \
                      bathroom or the garage), wide stereo, karaoke (the voice in the middle goes down) or mono. \
                      With none on (the default) they are out of the sound path. Bypassed while an ad plays. While \
                      an effect is on, the crossfade does not overlap the tracks.",
        cost: "Not measured yet.",
        default_on: true,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "crossfade",
        name: "Crossfade",
        summary: "Blends each track into the next.",
        description: "Fades each track into the next (6 s, equal power by default; the mixes are on their own page). \
                      A hidden second player plays the end of the track while the player moves on to the next one, \
                      so the two overlap; when it cannot (a sound effect on, a slow start), the track fades out and \
                      the next one fades in. The site still picks the next track, so repeat, shuffle and autoplay \
                      work as usual. Never over or into an ad, never on repeat-one.",
        cost: "Inside the noise: -1.3 points of CPU and -1 MB private against off (3 runs); the transition and its \
               second player are not measured yet.",
        // Experimental: off until it is reliable (see docs/DESIGN.md, Plugins).
        default_on: false,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "track_analysis",
        name: "Track analysis",
        summary: "Measures tempo, key and loudness for the crossfade and mixes.",
        description: "The first time a track plays from its start, measures its tempo, key (an estimate), where \
                      its sound starts and ends, and a loudness outline, on this PC only. Only those numbers are \
                      kept (in the profile), never audio. The crossfade, skip silence and the mixes use them.",
        cost: "Inside the noise: +2.9 points of CPU and -2 MB private against off (3 runs); the first minute of a \
               track not measured yet is not isolated.",
        // Experimental, like the crossfade.
        default_on: false,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "lyric_colors",
        name: "Lyric colors",
        summary: "Words named after a color glow in that color.",
        description: "A sung word named after a color (red, azul, violeta...) glows in that color, in the Lyrics \
                      tab, the floating lyrics and the mini player, and each verse of the Lyrics tab glows in one \
                      of the album's colors (with Album color on).",
        cost: "Not measured yet. A color word's glow is a layer of its own that only fades, like the line's.",
        // Experimental: a matter of taste, so it is opt-in.
        default_on: false,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "lyric_pulse",
        name: "Lyrics on the beat",
        summary: "The line being sung pulses on the beat.",
        description: "The glow of the line being sung pulses softly on the beat, in the Lyrics tab, once the \
                      track analysis has measured the track's tempo (from its second play). Off while paused.",
        cost: "Not measured yet. While it pulses the compositor draws every frame, which the resting lyrics \
               otherwise avoid.",
        // Experimental: it needs the track analysis, and it keeps the compositor busy.
        default_on: false,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "skip_silence",
        name: "Skip silence",
        summary: "Skips silence at the start and end of tracks.",
        description: "Skips silence at the start and the end of a track (never in the middle), using the track \
                      analysis when there is one. Never during an ad or after you seek in the track.",
        cost: "Inside the noise: +0.9 points of CPU and -3 MB private against off (3 runs).",
        // Experimental, like the crossfade.
        default_on: false,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "remote",
        name: "Phone remote",
        summary: "Control the player from your phone, on the same network.",
        description: "Lets phones you pair show what plays, the queue and the volume, and control them over the \
                      local network (never while an ad plays, except pause). Off, no port is open; on, only \
                      paired phones get anything, through an encrypted channel.",
        cost: "Not measured yet.",
        // Experimental: it opens a port, so it starts off.
        default_on: false,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "visualizer",
        name: "Visualizer",
        summary: "Bars or a wave under the artwork of the expanded player.",
        description: "Bars or a wave of the music under the artwork on the expanded player page, in the album's \
                      colors (Audio tab). Hidden while an ad plays.",
        cost: "Inside the noise with the expanded player closed: -1.1 points of CPU and -6 MB private against off \
               (3 runs); drawing with it open is not measured.",
        default_on: true,
        live: true,
        legacy: None,
    },
    Plugin {
        id: "sleep_timer",
        name: "Sleep timer",
        summary: "Pauses the music after a while, from the tray menu.",
        description: "A sleep timer in the tray menu: pauses the music after 15, 30, 45 or 60 minutes, or at the end \
                      of the track. Forgotten when the app closes. Needs Player controls.",
        cost: "Not measured yet. Nothing runs while no timer is set.",
        default_on: true,
        live: true,
        legacy: None,
    },
];

pub fn get(id: &str) -> Option<&'static Plugin> {
    PLUGINS.iter().find(|p| p.id == id)
}
