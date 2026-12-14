# Changelog

What changed in each release of feathertune. Installers are on the [releases page](https://github.com/bps2414/feathertune/releases). (pt-BR: [CHANGELOG.pt-BR.md](CHANGELOG.pt-BR.md))

## 1.8.1 — 2026-12-14

- **No more audio stutter in the background:** stopped the 2-minute forced garbage collection and working-set trims that hit the audio and renderer processes while music played. WebView2's audio service is now kept out of Windows Efficiency Mode (EcoQoS) at above-normal priority and never trimmed, and the renderer stays out of EcoQoS while playing. Full memory cleanup runs once after playback has been paused in the background for 15 seconds.
- **Much lighter while minimized or behind games:** minimizing the window now puts WebView2 in the same low-memory background state as the tray, lyrics and album-color lookups wait until a visible view needs them, the title bar skips 30 fps animations while unfocused, taskbar progress pauses behind full-screen apps and games, and the crossfade worker sleeps until near the fade window.
- **Lighter page scripts and Web Audio:** the Lyrics tab builds its lines only when opened and visible, background position pings run every 45 s without re-scanning the queue, and track analysis recycles its AudioWorklet and FFT buffers with zero per-frame allocations.
- Not verified yet in the running app: long background playback, gaming load and `measure.ps1` numbers on this build.

## 1.8.0 — 2026-12-13

- **A lighter app on Windows:** a pass over startup, CPU, memory and drawing. The page's data is sent as soon as the page is ready, the audio graph starts only when an effect, analysis, crossfade or the visualizer needs it, the lyrics keep fewer glowing layers, and the title bar, lyrics and covers reuse what they already drew.
- **Less memory in the tray:** while the window is hidden, the app frees the page's caches and trims the memory of its processes every two minutes.
- **Fewer tracker-filter checks:** with a short list, only requests to the listed hosts are checked.
- Not measured yet: the gains in CPU, memory and startup time.

## 1.7.0 — 2026-12-10

- **A new share editor:** share the song alone (the cover over a background made from its colors, a gradient when the cover has one), lyrics with the cover, or a short video of a part of the song. Open it from the lyrics' share button or from **Share song...** in the tray menu.
- **Videos and GIFs of the lyrics:** an MP4 or GIF of up to a minute (GIF up to 20 s) with the words lit in time, word by word. They have no sound.
- **Twelve templates** (Card, Cover, Bloom, Vinyl, Polaroid, Editorial, Receipt, Glass, Brat, Ink, Dark, Paper) in Story, Post, Square and Wide, with fonts, word animations, effects (duotone, dither, halftone, vignette, grain, glow) and saved presets.
- **Translation in the picture:** below the lyrics or in their place, in the language you choose.
- **The feathertune mark is optional.**
- Not verified yet in the running app: MP4 export on every PC (it needs the browser's H.264 encoder), copying to the clipboard, and each template on real tracks.

## 1.6.1 — 2026-12-01

- **Turntable without the tonearm:** the theme now shows only the cover and the spinning record.
- Not verified yet in the running app: the theme on this build.

## 1.6.0 — 2026-12-01

- **Immersive lyrics:** a clean view with only the cover, the synced lyrics and the player bar, in the window or in full screen. Open it from the new button in the player bar or with `I`, use `F` for full screen and `Esc` to leave; the bar hides while the mouse rests, and the view steps aside at once while an ad plays.
- **Six lyrics themes:** feathertune, Bloom, Velvet, Spark, Turntable (a record that spins out of its sleeve, with a tonearm that follows the song) and Sleeve (the whole cover, edge to edge). Choose one in the settings, with previews of the track playing, or from the view itself. It can also open by itself on the Lyrics tab.
- **Lyrics follow a seek:** the sung line stays lit and in the middle after jumping to another part of the song, without pausing and playing again.
- **Clicking a line jumps to it** also while the lyrics glide under the pointer, and in the immersive view.
- Not verified yet in the running app: the two lyrics fixes on this build, the new button at other display scales, and the immersive view's cost.

## 1.5.0 — 2026-12-01

- **A welcome on the first install:** the language lyrics are translated to, whether Discord shows what you play, starting with Windows, and the steps to your first synced lyrics. It shows once; who updates does not see it.
- **The phone app is signed with the project's own key** (0.2.3): the earlier ones used a template key that anyone has, so a fake update could have passed as ours. Android does not install this one over them: **uninstall the old phone app first**, then pair the phone again.
- **What it is, said plainly:** the README and the website say which site the app opens, with a full disclaimer, and explain why Windows warns about the installer and how to check it.
- Security updates of the dependencies (tokio, and the website's and the phone app's build tools).
- Not verified yet in the running app: the Discord choice of the welcome on a release build, and the phone app 0.2.3 on a phone.

## 1.4.2 — 2026-11-30

- **Check for updates from the settings:** the About page shows the version and a **Check for updates** button; when there is a newer one, **Update and restart** installs it and comes back in the same profile. It works with Launcher off too.
- Not verified yet in the running app: a real update through the button (this is the first version that has it).

## 1.4.1 — 2026-11-30

- **Your profile on the title bar:** the photo (or the initial) and the name of the profile in use, in a glass pill next to the app name, ringed in the album's color. Click it to open Account in the settings; it follows a new name or photo at once. In a narrow window the name goes first, then the pill.
- Not verified yet in the running app: how it looks on light covers, with a long name, at 150% scaling and in a narrow window.

## 1.4.0 — 2026-11-30

- **Profiles:** each one has its own account, settings, plugins, extensions, Last.fm, history, paired phones and window position. What you have today becomes the original profile, untouched; make others in the new **Account** page of the settings, from scratch or copying only the settings. Up to 8; they are kept apart, not protected by a password.
- **A profile screen when the app opens:** the selected profile's banner, dithered in its own colors, with the profiles on a frosted shelf. Ask always, open the last one or always one of them; hold Shift while opening to choose anyway, or use **Switch profile...** in the tray menu. It only shows when there is more than one profile, and never when starting with Windows.
- **Photo and banner** for each profile: pictures of your own, or one of four banners that come with the app. The screen's effect can be dither, glass or none (none also turns its animation off).
- Not verified yet in the running app: two real accounts and two Last.fm sessions side by side, a phone paired in each profile, and updating or uninstalling with several profiles. The Discord presence always uses the Discord account open on the PC.

## 1.3.1 — 2026-11-27

- **Stage: the opening card no longer stays on screen over the lyrics.** The cover, title and artist of the opening now leave when the first line comes, instead of staying behind the lyrics for the rest of the song.
- **Stage: the album cover loads again.** It tries the high-resolution cover first, then the cover as the site gives it, then the player's own, so a cover that fails at one size still shows; the high-resolution address now only changes the size and keeps the site's other options.
- Not verified yet in the running app: the opening leaving on time and the cover on several tracks.

## 1.3.0 — 2026-11-27

- **Stage rebuilt for a cinematic look:** replaced the blocky 8×8 background, harsh spotlights and sudden light-paper cuts with a smooth Gaussian-blurred cover canvas (`128×128`), A/B crossfades between tracks, subtle drifting aurora washes and consistent dark filmic grading (even on bright white covers).
- **Varied typography without stretching or neon repetition:** Stage now pairs Instrument Serif (regular and italic), Plus Jakarta Sans, Syne and Anybody across four art-direction moods (`cinema`, `editorial`, `poster`, `nocturne`) with distinct section roles between verses and choruses, dropping the per-word width stretching and duplicate neon glow layers.
- **Fluid animations and clean transitions:** replaced dry 0 ms pops, 1 ms letter blinks, stepped fades, white flashes and clipart stars with smooth filmic entrances (including soft-focus line illumination), graceful exits and composed framing across eight refined layouts.
- **Fixed album covers and duplicate opening art:** removed the detached flying cover overlay and updated live scenes in-place when late lyrics or backdrops arrive for the same track, eliminating duplicate covers; covers now sit in explicit square frames with high-resolution URLs, 4:3 video letterbox cropping, smooth load fade-in and error fallbacks, and Credits no longer overlap "Up next".
- Not verified yet in the running app: Stage visual flow across different tracks and cover types, cover loading on 4:3/16:9 thumbnails, and CPU/GPU cost while open.

## 1.2.2 — 2026-11-26

- **Taskbar progress is now configurable:** turn off **Taskbar progress** under General > Window and tray > Taskbar controls (`[taskbar] progress = false`) to remove the progress bar (and its yellow paused state) from the taskbar icon immediately, without losing the thumbnail playback buttons.

## 1.2.1 — 2026-11-23

- **Stage is now Experimental:** it starts off and its title bar button is gone until you turn it on in the settings and restart the app. If you used it, turn it back on in the settings.

## 1.2.0 — 2026-11-17

- **Stage: a full-screen lyrics show** (Lyrics): open Stage from the Lyrics tab or the title bar for a directed full-screen view with words born with the voice, varied scene layouts, duet sides, instrumental cuts, echo lines and a light paper look alongside the dark one.
- **Track analysis on the audio clock** (Experimental): beats and loudness are timed by the audio clock itself and tempo is refined across the whole track, keeping beat effects steady and carrying analysis across an overlapping crossfade.
- **Lighter Lyrics tab and shell:** lyric lines no longer stay promoted to separate GPU layers when idle, the tray icon is shared across updates, and config, stats and extension storage write atomically so an interrupted save never leaves a half-written file.
- **Steadier crossfade, sound effects and ad bypass:** a track ending later than expected holds the fade instead of popping back to full volume, skip-silence and Automatic effects level avoid false triggers, and every audio effect, fade and transition voice steps aside cleanly when an ad starts.
- **Phone remote 0.2.2 and extensions:** pairing waits for an encrypted confirmation before consuming the one-time code, the phone app keeps screen updates smooth and handles unavailable secure storage cleanly, extension network requests stay on public hosts, WASM extensions run with fuel and bounded timers, and an extension update that asks for new permissions waits for your approval.
- Not verified yet in the running app: Stage across a full session, the audio timing and crossfade fixes by ear, and phone remote 0.2.2 pairing on a live Wi-Fi network; plugin cost measurements are pending.

## 1.1.1 — 2026-11-16

- **New sound effect: party in the next room** (Audio): the music muffled through a wall, as if you were in the bathroom or the garage of a party.
- **Sound effects combine:** each effect has its own switch now, so you can turn on several at once (say, party plus reverb). A `config.toml` with one effect keeps it.
- **Fonts for the Lyrics tab** (Lyrics): pick a font, download one from a library of free fonts (cursive, handwriting, display, sans and serif) or import your own file (TTF, OTF, WOFF, WOFF2).
- **Crossfade:** the simple fade now follows the track's real length when it changes late (154 s becoming 153.6 s), so it ends with the track instead of spilling onto the start of the next one, which then jumped up.
- **Lyrics on the beat** (Experimental): the glow's beat is much softer and no longer jumps to resync every few beats; it read as the glow twinkling.
- Not verified yet in the running app: the new effect by ear, the fonts in the Lyrics tab and the crossfade fix on the track that showed it.

## 1.1.0 — 2026-11-16

- **Lighter lyrics, same look.** The words, the translation and the romanization now light up without the line being painted again at every frame, and the glow behind the cover is a ready picture instead of a live blur. This is where a slow PC stuttered in the Lyrics tab.
- **Effects level** (Appearance): Automatic, Full or Light. Light keeps the look with less to draw: fewer lyric lines prepared ahead, a plain player bar instead of frosted glass, a still background, no glow pulse and a visualizer at half the frame rate. Automatic stays on Full unless the app sees the PC cannot keep up.
- **Crossfade rebuilt (Experimental).** The hidden second player now plays the end of the current track while the player moves on to the next one at the start of the fade. No more seek in the middle of the next track, and the title, the lyrics and the scrobble change with the sound. It also copies your equalizer and compressor. When it cannot overlap, the app falls back to the simple fade, as before.
- **Sound effects** (Audio): 8D, reverb, wide stereo, karaoke or mono. Off ("None") by default, and bypassed while an ad plays. While an effect is on, the crossfade does not overlap the tracks.
- **Sleep timer** in the tray menu: pauses the music after 15, 30, 45 or 60 minutes, or at the end of the track.
- Not measured yet: the cost of the new features. The new crossfade, the effects and the automatic effects level have not been tried on many PCs and accounts; reports are welcome.

## 1.0.0 — 2026-11-16

- **feathertune 1.0: the first stable release.** Nothing new to learn: it is 0.7.5 made official. From here on, every 1.x keeps your profile, the `config.toml` keys and extensions written for API 1 working. Features marked Experimental (crossfade and mixes, skip silence, track analysis, lyric colors, lyrics on the beat, phone remote) stay off by default and may still change.
- **Clearer docs:** the README marks every experimental feature, the extension guide says what the API promises, and the security policy covers extensions and the phone remote.

## 0.7.5 — 2026-11-13

- **Settings, redesigned.** The settings are now pages in a sidebar with icons (General, Appearance, Lyrics, Audio, Mixes, Shortcuts, Integrations, Phone remote, Extensions, Stats, About), grouped by subject. Each feature is one row: its name, one short line and its switch; the full description and its cost are behind the "i" button, and its options show only while it is on. Experimental features sit on the page of their subject with an Experimental mark, instead of a tab of their own. Search shows the matching rows of every page.
- **The settings window opens centered over the player** and belongs to it: no second button on the taskbar, it stays above the player and minimizes with it. Opened from the tray with the player hidden, it opens centered on the screen.
- **The lyrics' glow no longer flickers on the beat** (Lyrics on the beat, Experimental): it dipped and jumped back to full at every beat, and jumped again whenever a word lit up. It now dips and rises back smoothly.

## 0.7.3 — 2026-11-11

- **A smaller app.** The tracker filter no longer carries a full ad-filter engine for its ten hosts: the program is 1.2 MB smaller and builds faster. It blocks the same hosts. Extra rules in `privacy-list.txt` still work when they name a whole host (`||host^`); other kinds of rules are now ignored.
- **The crossfade's second player lives for less time:** it opens 25 s before the fade instead of 40 s.

## 0.7.2 — 2026-11-11

- **Crossfade that really overlaps (Experimental).** The two tracks now play together during every crossfade, not only in a playlist with its mix on: a hidden second player plays the start of the next track while the current one fades out. It follows your volume and mute, and when it cannot play the app falls back to the old fade. The crossfade settings show how the last transition went and why.
- **Steadier transitions.** A second player still loading no longer counts as an ad or a refusal and turns the overlap off, a fade is no longer lost when the track's length changes near its end, and the playlist is found away from the player page too.
- **Track analysis** also measures a track that came in through the second player, and the track's length is checked against the queue's.

## 0.7.1 — 2026-11-02

- **The app no longer opens signed out.** Google tied the sign-in to a short-lived, device-bound cookie that the embedded browser did not renew, so every start showed "Sign in" until you clicked it. The app now asks for the plain long-lived sign-in cookies. Sign in once more after updating; it should then stay.

## 0.7.0 — 2026-10-28

- **Extensions: plugins made by anyone, imported by you.** A new Extensions tab in the settings imports a folder, a `.zip`, or a single `.css` (a theme) or `.js`, by picking or dropping it. An extension can restyle the page, run code in it and run WebAssembly in a sandbox. Each one asks for its permissions (player control, storage, notifications, requests to the sites it names) and starts off until you switch it on. Its settings are drawn in the tab, and its errors show under it. Extensions are your own code: the app does not review them, so import only what you trust.
- **For authors:** a guide (docs/EXTENSIONS.md), types for the page API, a Rust crate for the WebAssembly side and three examples: a theme, a track card and a track counter.

## 0.6.3 — 2026-10-27

- **Fewer tracks left without lyrics when a source is busy.** LRCLIB, often the only source with a track's lyrics, answers "busy" (503) in bursts, and one retry after 1 s was not enough: the lyrics only showed after skipping away and back. A server error, a timeout or a network error is now asked again after 1, 3 and 8 s.

## 0.6.2 — 2026-10-27

- **Lyrics found for tracks whose length was read wrong.** The player sometimes reports only what is loaded so far (20 s, then 38 s, then 50 s...), so the lyrics sources missed the track until that number came near the real length. The track's length now comes from the queue when the two are far apart.

## 0.6.1 — 2026-10-27

- **Less work at each lyric line switch.** Every time the scroll moved on from a line it worked out its path to the end of the song; it now stops where the view next rests. It moves exactly as before.
- **The floating lyrics draw only when they change** (a new line or word, the roll, the lock), not at every player event.
- **Lyrics sent again unchanged are no longer rebuilt** (for example after a setting that does not change them).

## 0.6.0 — 2026-10-27

- **A lighter app.** The lyrics' scroll stops drawing while the view rests on a line, the title bar's drift draws less often, and ambient mode's background is now a soft picture made once per cover instead of a blur redone at every step.
- **Lyrics: dots in the breaks.** The intro and every instrumental break of 4 s or more show three dots that fill up on the song's time (Lyric effects, on).
- **Lyrics look, in the settings' Lyrics tab:** text size, alignment (left, center or right) and the glow (off is the lightest). Hover a line to see its time.
- **New options, off by default:** a duet layout (the first singer on the left, the second on the right, together in the middle), the source's romanization under lines in other scripts, and two experimental plugins: Lyric colors (a sung word named after a color, like "violet, blue, green, red", glows in that color, and each verse glows in one of the album's colors) and Lyrics on the beat (the sung line's glow pulses on the tempo the track analysis measured).
- Lyrics already cached are looked up again once.

## 0.5.3 — 2026-10-27

- **The lyrics no longer vanish and come back when the page changes.** Going from Home or the Library to the player page with the same song playing wiped the lines and looked them up again, with the lines swapping up to three times. A song is now its title and artist, not its video id.
- **Fewer tracks left without lyrics.** A source answering with a server error (503) is asked once more after 1 s, and a "not found" kept from before asks again only the sources that failed. A length that wobbles between tracks no longer cancels a lookup under way, and a title with an invisible character (a word joiner) finds its lyrics.
- **The first lines wait 0.3 s for a better source**, so the lyrics are built once instead of changing two or three times as each source answers.
- **The lyrics cache stops filling with misses.** It is now per title, artist and length (not album), and the "not found" entries are the first removed when it is full. Lyrics already cached are looked up again once.

## 0.5.2 — 2026-10-27

- **Lyrics translation tries again when the server fails.** When the translation service answered with a server error (503), the track stayed untranslated until the next one; the request is now sent again after 1 s and after 3 s.

## 0.5.1 — 2026-10-27

- **Playing a playlist from the phone no longer gets stuck.** The PC showed a "Leave site?" dialog and waited on it; the playlist now just starts.
- **Tap a track in the phone's queue to play it.** The tap reached the PC but the track did not start; it does now.
- **Play next moves the track.** It used to leave the track where it was and add a copy after the playing one.
- **No more dragging in the phone's queue.** The site ignored the drag; use a track's menu for Play next and Remove. Android APK: `feathertune-remote-0.2.1.apk`, attached to this release; it installs over 0.2.0.

## 0.5.0 — 2026-10-26

- **Phone remote: a new look.** The player sits on a gradient from the album's colors, with an "up next" bar, a Player and a Library tab, and the queue in a sheet. The app now has its own icon (the PC app's feather) and a start screen.
- **Live volume from the phone.** The PC's volume follows the slider while you drag it, not only when you let go.
- **Reorder the queue from the phone.** Drag a track by its handle, or use a track's menu for Play next and Remove.
- **Play a playlist of your library from the phone.** The Library tab lists the playlists of the site's sidebar; tap one to play it on the PC.
- The remote protocol is now version 2. The 0.1.0 phone app still works with this PC; the new phone app hides queue editing and the library on an older PC and asks to update it. Android APK: `feathertune-remote-0.2.0.apk`, attached to this release; it installs over 0.1.0.

## 0.4.1 — 2026-10-24

- **Enable Lyrics tab when external lyrics are found.** When YouTube Music says a track has no lyrics (the Lyrics tab button is grayed out/disabled), but feathertune finds synchronized lyrics from external sources, the tab button is now automatically enabled and clickable so you can open and view the lyrics.

## 0.4.0 — 2026-10-23

- **Phone remote control (highly experimental preview).** Control feathertune playback on a paired PC over the local network (Now Playing, Queue with tap to play, seek, volume, play/pause, next/previous). End-to-end encrypted with the Noise Protocol (`Noise_IKpsk2` pairing via one-time QR code confirmed on the PC, `Noise_KK` for later sessions). Off by default in Settings > Experimental.
- **Android remote APK attached.** An early, highly experimental standalone Android build (`feathertune-remote-0.1.0.apk`) is attached to this release for testing and feedback.

## 0.3.1 — 2026-10-23

- **Synced lyrics on every track of a queue.** When tracks played back to back, the song length and time kept counting from the first track, so lyrics were looked up with the wrong length and often not found, and crossfade, skip silence and track analysis worked only on the first track. Every feature now uses the track's own time.
- **Lyrics tab before the first line.** The first lines start at the top of the tab instead of sitting under an empty half, and the lines to come are lit as the next ones.
- **Game mode button.** While on, it is green with a dot under it, also with the pointer over it. The floating lyrics no longer reopen when game mode is turned off and on again quickly.

## 0.3.0 — 2026-10-22

- **Lyrics tab without lag.** The lyrics now glide on the graphics side, on their own clock in time with the song, so a busy page no longer makes them stutter or drop frames. A line that ends no longer repaints itself, the next lines are prepared before they come on screen, and ambient mode's background holds still while the lyrics show. Same look, same speed.
- **Continuous scroll on fast songs.** In fast parts the Lyrics tab flows at the part's pace instead of speeding up and slowing down with each line.
- **New icon.** A feather.

## 0.2.7 — 2026-10-22

- **Overlapping lyrics on fast songs.** When a second voice or an echo starts before the line before it ends, both lines now stay lit and light their own words until each one is done, instead of the first being cut off at the start of the next. Each line keeps its end time from the source.
- **Background vocals.** Lyrics with background vocals show them as a smaller line under the main one, lit word by word, instead of leaving them out.
- **Smoother Lyrics tab.** Lines now fade and grow without being painted again, and the glow (same look, same album color) is a layer of its own, so a line change or a lighting word no longer repaints a blur. Lyrics cached before this release are fetched again once to get the line ends.

## 0.2.6 — 2026-10-21

- **Synced lyrics no longer go missing after a track change.** At an automatic track change or after an ad the lyrics were looked up with the wrong song length, so no source matched and the track stayed without synced lyrics until it was played again. The lookup now waits until the track's details settle, asks again if the length changes, and a slow lookup no longer holds up the next track.
- **Translations come sooner.** They no longer wait for the slowest lyrics source.
- **Smoother Lyrics tab.** The stutter when the next line lights up and the scroll comes to rest is gone, and the scroll glides without 1-pixel steps.
- **Game mode.** A controller button on the title bar turns off at once the features measured as the costliest (synced lyrics in the page, ambient mode, the floating and share lyrics windows); a second click brings them back.
- **Export diagnostics** (Settings > Advanced): a text file with what the app did, to send when something goes wrong.

## 0.2.5 — 2026-10-21

- **Word-by-word lyrics on fast songs.** Words light right when they are sung, also with the window not in front, and fast words light at once instead of fading in behind the voice. The Lyrics tab scrolls at a steady pace through fast lines instead of stopping at each one, and no longer trails the current line.

## 0.2.4 — 2026-10-21

- **The app in Portuguese (Brazil).** Menus, mini player, floating and shared lyrics, the start screen, the settings and What's new follow Windows' language; pick English or Português in the General tab of the settings (applies after a restart).

## 0.2.3 — 2026-10-21

- **Lyrics translation.** A translation under each synced line, in Windows' language by default (or one picked in the Lyrics tab of the settings): the source's own translation when it has one, else a machine translation made for lyrics. The original still lights word by word; the translation lights with its line. The floating lyrics and the mini player show it in place of the next line. Lines already in that language get none, and it can be turned off.

## 0.2.2 — 2026-10-21

- **Discord Rich Presence works out of the box.** The release carries its own Discord application id, so there is nothing to set up; an id typed in the settings still takes its place.

## 0.2.1 — 2026-10-21

- **The window opens after the start screen, maximized.** It could stay in the tray, or come up at its normal size when it had been maximized.

## 0.2.0 — 2026-10-21

**Experimental release.** The new audio features (crossfade, mixes, skip silence, track analysis) are still rough and may misbehave, so they start off, in the new Experimental tab of the settings. Everything else is on as usual.

### Lyrics
- **Word by word more often.** Two more open sources timed word by word, all sources asked at once: the first answer shows right away and a word-timed one replaces it when it comes.
- **Estimated word timing** for lyrics timed only by line, from syllables and the song's own pace (it can be turned off), plus a timing offset.
- **A Lyrics tab** in the settings to pick and order the sources.

### Audio
- **Equalizer** (10 bands, presets) and **compressor** (soft, night, strong), on this PC only. Every effect is bypassed while an ad plays.
- **Visualizer:** bars or a wave under the artwork on the expanded player.
- **Experimental:** crossfade with curves, fade-in and echo out; skip silence at the start and end of a track; local track analysis (tempo, key, loudness); mixes per playlist and per pair of tracks, with overlapping transitions when the account allows it.

### Player
- **Back and forward** buttons on the title bar.
- **Song mode:** picks the song version of a track over the video, so no video is decoded.
- **Precise volume:** the mouse wheel over the player changes the volume by 2% (10% with Shift), with optional global keys.
- **Skip disliked tracks** that start already marked with a dislike.

### Window and settings
- **Fullscreen** from the player fills the window and leaves cleanly; the page lays out again after a display or DPI change. "Reload page" in the tray.
- **The settings tabs are a sidebar**, so every tab is in sight, plus a search over all of them.
- **What's new:** after an update the settings open on this list.

## 0.1.7 — 2026-10-20

- **Long playlists no longer fade out.** With ambient mode on, the track list of a long playlist or album faded to nothing a few rows down the page. It scrolls normally again.

## 0.1.6 — 2026-10-20

### Mini player
- **Lyrics roll smoothly.** On a line change the next line rises into place and grows, the old one fades out upward and the new next line comes in from below. Lines no longer sit on top of each other.
- **Bigger, clearer buttons.** Play/pause is a large disc, previous and next have larger targets, and the top buttons (lyrics, full window, close) sit on soft pills and say what they do when you hover them.

### Share lyrics
- **A prettier card.** The album's main color tints the quote mark, a bar beside the lines and the skip dots. The lines get a soft shadow, the cover a light rim, Ink and Dark a vignette, and every look a fine film grain.
- **A real music note** in the footer, drawn on a tinted disc, instead of the old font glyph.

## 0.1.5 — 2026-10-20

- **Share button in the title bar**, shown only while the track has synced lyrics.
- **Nicer share card:** large quote mark, soft sheen, glass edge, bigger cover, and a footer with the album. No app name on the card.
- **Lyrics in the mini player:** a new button adds a band with the current line and the next one.
- **Tray menu fix:** it no longer stays open after you click somewhere else.

## 0.1.4 — 2026-10-20

- **Share lyrics:** pick any lines (up to 8, Shift-click for a range) and get a picture card in four looks: Cover, Ink, Dark and Paper. Copy it to the clipboard or save it as a 1080 px PNG.
- **Floating lyrics:** the current and next line float over the desktop, click-through when locked.
- **Taskbar controls:** previous, play/pause and next on the taskbar thumbnail, plus track progress on the button.
- **Themed tray menu** in the album's colors.
- **Listening stats:** local history with a Stats tab in the settings and CSV export.
- **Lyrics scroll** parks on the current line and moves on around the switch, so a line that is ending is not already high up.

## 0.1.3 — 2026-10-20

- **Lyrics:** lines cross-fade, and while a song plays the list scrolls in time with it, easing after seeks, clicks and manual scrolls.
- **Animations** follow their own switches in the settings, not Windows' animation effects.
- **Ambient mode** is on by default, like every plugin.
- **Fix:** the site's backdrop no longer repeats as a line every half screen in ambient mode.

## 0.1.2 — 2026-10-20

- **Start screen** that shows what the app is doing while it checks for updates and preloads the site.
- **Self-update** from the latest release: downloaded, checked against its SHA-256 and installed silently, then the app restarts. Only installed copies update themselves.
- **Lyrics:** larger text, lines fade by distance from the current one, click a line to seek.
- **Fix:** the settings' "Restart now" bar was always visible.

## 0.1.1 — 2026-10-20

- **Fix: Last.fm scrobbling.** The scrobbler stopped at its first deadline, so nothing was scrobbled.
- **Lyrics:** larger text, and entries with word timing light up word by word.
- **Discord:** richer presence with the track's artwork, links and a button.
- **Ambient mode:** the top backdrop fades out cleanly; solid search box.

## 0.1.0 — 2026-10-20

First release.

- The site's official web player in a lean WebView2 window, with media keys and a tray icon.
- **Native title bar** in a liquid-glass look tinted by the album, and a **native mini player**, always on top.
- **Settings window** with a switch for every plugin and shortcut fields.
- **Album colors** on the title bar, mini player and page, plus an optional **ambient mode**.
- **Synced lyrics** from LRCLIB in the site's Lyrics tab.
- **Last.fm** scrobbling (with an offline queue) and **Discord** Rich Presence.
- **Privacy filter** for trackers (privacy lists only; ads and playback are never touched).
- **Per-user installer** that can also delete your data on uninstall if you tick the box.
