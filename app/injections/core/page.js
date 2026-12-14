// Player state bridge (always on). Reads navigator.mediaSession.metadata and the <video> and
// sends them to Rust through the `player_state` command: right away on a track, play/pause or
// seek change, plus a position refresh every 15 s while playing (Rust extrapolates in between).
// Each IPC call is a fetch with a CORS preflight: sending every second cost ~3% CPU (measured).
// With them go the player's volume, mute and ad flag (a volume or ad change is sent right away, from the
// video's volumechange and an observer on the player's classes), and where the track plays from: the
// playlist (`list=` of the URL, for the mixes), the next track and, when it changed, the queue (at most
// 200 tracks, with or without a playlist: radio and autoplay too) and the playing track's index in it,
// read from the site's state on a track change and when the queue's DOM changes (an observer, no polling).
// The playlists of the library (id and title, as the sidebar lists them, at most 100) go alone, for the phone
// remote: when the sidebar's DOM changes (an observer), so also before anything plays.
// One-way: Rust never sends anything back through here.
// The site plays a queue back to back on one <video> (gapless): the next track is appended after the
// one playing, so the video's time and duration go on counting from the first track. The player's
// public API has the track's own; `feathertune.clock` (for every module) turns the video's time into
// the track's. The offset only changes at a track change, so it moves only by more than a second (the
// player's time may be a moment behind the video's).
// The player's duration can be wrong too, under or over the track's (30 s, 50 s, 274 s, then 312 s for
// a 295 s track): the playing queue entry's own length (`queueLength`, read with the queue in `where`)
// wins when the two are far apart for the same video.
let cachedPlayer = null;
let cachedPlayerBar = null;
let video = null;
const getPlayer = () => (cachedPlayer?.isConnected ? cachedPlayer : (cachedPlayer = document.querySelector('#movie_player')));
const getPlayerBar = () =>
  cachedPlayerBar?.isConnected ? cachedPlayerBar : (cachedPlayerBar = document.querySelector('ytmusic-player-bar'));
const getVideo = () => (video?.isConnected ? video : (video = document.querySelector('video')));
feathertune.dom = Object.freeze({ player: getPlayer, playerBar: getPlayerBar, video: getVideo });

const gcHooks = [];
feathertune.onGc = (f) => {
  if (typeof f === 'function') gcHooks.push(f);
};
feathertune.gc = () => {
  try {
    performance.clearResourceTimings?.();
    performance.clearMarks?.();
    performance.clearMeasures?.();
  } catch {}
  for (const f of gcHooks) {
    try {
      f();
    } catch {}
  }
};

let queueLength = { id: null, secs: 0 };
const trusted = (secs, id) =>
  secs > 0 && queueLength.id === id && queueLength.secs > 0 && Math.abs(secs - queueLength.secs) > 3 ? queueLength.secs : secs;
let trackOffset = 0;
// Right after a seek the player's time can still be the old one, which would read as another offset: until
// it settles, the same track keeps the one it has.
const SEEK_SETTLE_MS = 600;
let seekAt = -Infinity;
let seekId = null;
const playerId = () => getPlayer()?.getVideoData?.()?.video_id ?? null;
const markSeek = () => {
  seekAt = performance.now();
  try {
    seekId = playerId();
  } catch {}
};
for (const type of ['seeking', 'seeked']) {
  document.addEventListener(
    type,
    (e) => {
      if (e.target instanceof HTMLVideoElement) markSeek();
    },
    true,
  );
}
const offsetOf = (video) => {
  try {
    const t = getPlayer()?.getCurrentTime?.();
    if (Number.isFinite(t) && Number.isFinite(video.currentTime)) {
      const o = Math.max(0, video.currentTime - t);
      if (Math.abs(o - trackOffset) > 1) {
        const settling = video.seeking || performance.now() - seekAt < SEEK_SETTLE_MS;
        if (settling && playerId() === seekId) return trackOffset;
        trackOffset = o < 1 ? 0 : o;
      } else if (!video.paused && t > 2 && Math.abs(o - trackOffset) > 0.02) trackOffset = o;
    }
  } catch {}
  return trackOffset;
};
feathertune.clock = Object.freeze({
  // The track's time (s) at the video's time now.
  time: (video) => Math.max(0, video.currentTime - offsetOf(video)),
  // The track's length (s): the player's checked against the queue's, else the queue's, else the
  // video's (no queue appended after it).
  duration: (video) => {
    try {
      const p = getPlayer();
      const id = p?.getVideoData?.()?.video_id;
      const d = p?.getDuration?.();
      if (Number.isFinite(d) && d > 0) return trusted(d, id);
      if (queueLength.id === id && queueLength.secs > 0) return queueLength.secs;
    } catch {}
    return video.duration;
  },
  // Moves the video to `t` s into the track.
  seek: (video, t) => {
    const to = t + offsetOf(video);
    markSeek();
    video.currentTime = to;
  },
});
if (window.top !== window) return;

const SELECTORS = {
  // Its classes say when an ad plays.
  player: '#movie_player',
  // Its getState() is the site's state: `queue.items`, `selectedItemIndex`, `automixItems`, `repeatMode`.
  playerBar: 'ytmusic-player-bar',
  queue: '#queue',
  // The sidebar, and its entries (a playlist's `data` browses to `VL<list>`; else its link has `list=`).
  guide: 'ytmusic-guide-renderer',
  guideEntries: 'ytmusic-guide-entry-renderer',
  guideLink: 'a[href*="list="], a[href*="browse/VL"]',
};
const MAX_LIBRARY = 100;
const LIBRARY_SETTLE_MS = 1000;
// Tries to find the sidebar after load (it renders late); no polling once it is found or after the last try.
const GUIDE_TRIES_MS = [1000, 3000, 8000, 20000];
const REFRESH_MS = 15000;
// While hidden in the tray or minimized, Rust extrapolates position_now() cleanly and every real state
// change (track, play/pause, seek, volume, ad) is still sent immediately, so periodic pings can be 3x rarer.
const HIDDEN_REFRESH_MS = 45000;
const MAX_QUEUE = 200;
const QUEUE_SETTLE_MS = 500;
const VOLUME_SETTLE_MS = 150;
let lastKey = '';
let lastSent = 0;
let lastQueue = '';
let lastWhere = '';
let lastWhereObj = null;
let lastTrackId = null;
let lastAd = false;

const cleanText = (s, max) =>
  String(s || '')
    .replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g, '')
    .trim()
    .slice(0, max);

const adShowing = () => {
  const p = getPlayer();
  if (p && (p.classList.contains('ad-showing') || p.classList.contains('ad-interrupting'))) return true;
  try {
    return getPlayerBar()?.getState?.()?.player?.adPlaying === true;
  } catch {
    return false;
  }
};

// The player's own volume (0-100) and mute, through its public API; the video's when that is missing.
const volumeOf = (video) => {
  let p = null;
  try {
    p = getPlayer();
  } catch {}
  const v = p?.getVolume?.();
  const volume = Number.isFinite(v) ? v : video.volume * 100;
  const muted = typeof p?.isMuted === 'function' ? !!p.isMuted() : video.muted;
  return { volume: Math.max(0, Math.min(100, Math.round(volume))), muted };
};

// The playing video's id: the player's (the URL only has `v=` on the player page), else the URL's.
const videoId = () => {
  let id = null;
  try {
    id = getPlayer()?.getVideoData?.()?.video_id;
  } catch {}
  if (typeof id === 'string' && /^[A-Za-z0-9_-]{11}$/.test(id)) return id;
  const fromUrl = new URLSearchParams(location.search).get('v');
  return typeof fromUrl === 'string' && /^[A-Za-z0-9_-]{11}$/.test(fromUrl) ? fromUrl : null;
};

// The track's length: the player's. While the player has none (between tracks) it is 0 (unknown) and not
// the <video>'s, which in a gapless queue counts the tracks appended after it. Without the player's API
// (the site changed) the <video>'s is all there is.
const lengthOf = (video) => {
  try {
    const p = getPlayer();
    if (typeof p?.getDuration === 'function') {
      const d = p.getDuration();
      return Number.isFinite(d) && d > 0 ? d : 0;
    }
  } catch {}
  return video.duration;
};

// The playing queue entry's own length ("3:56" is 236), read with the queue in `where`. The player's
// getDuration sometimes answers only what is loaded so far (20 s, then 38 s, then 50 s...), which makes the
// lyrics sources miss the track and the crossfade plan its fade too early (see `queueLength`).
const lengthSeconds = (r) => {
  const t = r?.lengthText?.simpleText ?? (r?.lengthText?.runs || []).map((x) => x.text).join('');
  const parts = String(t || '').split(':').map(Number);
  if (parts.length > 3 || parts.some((n) => !Number.isInteger(n) || n < 0)) return 0;
  return parts.reduce((total, n) => total * 60 + n, 0);
};

// While an ad plays the <video> is the ad's, so its duration is not the track's: it goes as 0 (unknown).
const read = (video) => {
  const m = navigator.mediaSession?.metadata;
  const title = cleanText(m?.title, 512);
  if (!title) return null;
  const art = m.artwork?.length ? m.artwork[m.artwork.length - 1].src : null;
  const id = videoId();
  const ad = adShowing();
  const num = (x) => (Number.isFinite(x) ? Math.round(x * 10) / 10 : 0);
  return {
    ...volumeOf(video),
    ad,
    id,
    title,
    artist: cleanText(m.artist, 512),
    album: cleanText(m.album, 512),
    artwork: art,
    duration: ad ? 0 : num(trusted(lengthOf(video), id)),
    position: Math.max(0, num(feathertune.clock.time(video))),
    paused: video.paused,
  };
};

// A queue entry of the site's state as { id, title, artist }, or null.
const item = (entry) => {
  const r =
    entry?.playlistPanelVideoRenderer || entry?.playlistPanelVideoWrapperRenderer?.primaryRenderer?.playlistPanelVideoRenderer;
  const text = (t) => cleanText((t?.runs || []).map((x) => x.text).join(''), 200);
  if (!r?.videoId || !/^[A-Za-z0-9_-]{11}$/.test(r.videoId)) return null;
  return { id: r.videoId, title: text(r.title), artist: text(r.shortBylineText || r.longBylineText).split(' • ')[0] };
};
// The playlist the player is on: the player's own (the URL only has `list=` on the player page), else the
// URL's.
const playlistId = () => {
  let id = null;
  try {
    id = getPlayer()?.getPlaylistId?.();
  } catch {}
  return typeof id === 'string' && id ? id : new URLSearchParams(location.search).get('list');
};
// The playlist, the next track (repeat-one: this one; at the end: the first on repeat-all, else
// autoplay's first), the queue and the playing track's index in it (`current`, null when unknown).
const where = () => {
  const list = playlistId();
  const out = { list: list && /^[A-Za-z0-9_-]{1,64}$/.test(list) ? list : null, next: null, queue: [], current: null };
  let q = null;
  try {
    q = getPlayerBar()?.getState?.()?.queue;
  } catch {}
  if (!q || !Array.isArray(q.items)) return out;
  const items = q.items.map(item);
  out.queue = items.filter(Boolean).slice(0, MAX_QUEUE);
  // The site's index lags a track change: the playing track's own entry, when it has one.
  const selected = q.selectedItemIndex;
  const id = videoId();
  const found = items[selected]?.id === id ? selected : items.findIndex((x) => x?.id === id);
  const i = found >= 0 ? found : selected;
  if (Number.isInteger(i)) {
    const r = q.items[i]?.playlistPanelVideoRenderer || q.items[i]?.playlistPanelVideoWrapperRenderer?.primaryRenderer?.playlistPanelVideoRenderer;
    queueLength = { id: r?.videoId ?? null, secs: lengthSeconds(r) };
    // An index into the list without the entries that could not be read.
    if (items[i]) {
      const at = items.slice(0, i).filter(Boolean).length;
      if (at < out.queue.length) out.current = at;
    }
    if (q.repeatMode === 'ONE') out.next = items[i];
    else if (i + 1 < items.length) out.next = items[i + 1];
    else if (q.repeatMode === 'ALL') out.next = items[0];
    else out.next = item(q.automixItems?.[0]);
  }
  out.next ||= null;
  return out;
};

// `queueChanged`: the queue's DOM changed, so the next track and the queue are read again.
const send = (video, force, queueChanged = false) => {
  const s = read(video);
  if (!s) return;
  lastAd = s.ad;
  const key = [s.id, s.title, s.artist, s.album, s.artwork, s.duration, s.paused, s.volume, s.muted, s.ad].join('\u0000');
  const now = performance.now();
  const refreshMs = document.hidden ? HIDDEN_REFRESH_MS : REFRESH_MS;
  const due = force || (!s.paused && now - lastSent >= refreshMs);
  if (key === lastKey && !due && !queueChanged) return;
  // On periodic position refreshes / seeks of the same track with no queue mutation, reuse the cached
  // queue context instead of walking and mapping up to 200 queue entries again.
  let w = lastWhereObj;
  let sendQueue = false;
  if (key !== lastKey || queueChanged || !w) {
    w = where();
    s.duration = Math.round(trusted(s.duration, s.id) * 10) / 10;
    const whereKey = [w.list, w.next?.id, w.current].join('\u0000');
    const queueKey = w.queue.map((x) => x.id).join(',');
    if (key === lastKey && !due && whereKey === lastWhere && queueKey === lastQueue) return;
    lastWhere = whereKey;
    lastWhereObj = { list: w.list, next: w.next, current: w.current };
    if (queueKey !== lastQueue) {
      lastQueue = queueKey;
      sendQueue = true;
    }
  } else {
    s.duration = Math.round(trusted(s.duration, s.id) * 10) / 10;
  }
  if (s.id && s.id !== lastTrackId) {
    lastTrackId = s.id;
    try {
      performance.clearResourceTimings?.();
    } catch {}
  }
  lastKey = key;
  lastSent = now;
  s.list = w.list;
  s.next = w.next;
  s.current = w.current;
  if (sendQueue) s.queue = w.queue;
  window.__TAURI_INTERNALS__?.invoke('player_state', { state: JSON.stringify(s) }).catch(() => {});
  // The imported extensions' page code gets the same state (injections/extensions/page.js), when any runs.
  try {
    feathertune.ext?.state(s);
  } catch {}
};

// The queue's DOM changed (a track added, shuffle, the queue refilled): send what changed, once it settles.
let settle = 0;
let watched = null;
const queueObserver = new MutationObserver(() => {
  clearTimeout(settle);
  settle = setTimeout(() => video && send(video, false, true), QUEUE_SETTLE_MS);
});
const watchQueue = () => {
  const queue = document.querySelector(SELECTORS.queue);
  if (!queue || queue === watched) return;
  queueObserver.disconnect();
  queueObserver.observe(queue, { childList: true, subtree: true });
  watched = queue;
};

// A sidebar entry as { list, title }, or null when it is not a playlist.
const playlist = (entry) => {
  const browse = entry.data?.navigationEndpoint?.browseEndpoint?.browseId;
  let list = typeof browse === 'string' && browse.startsWith('VL') ? browse.slice(2) : null;
  if (!list) {
    const href = entry.querySelector(SELECTORS.guideLink)?.getAttribute('href') || '';
    list = new URLSearchParams(href.split('?')[1] || '').get('list') || (href.match(/browse\/VL([A-Za-z0-9_-]+)/) || [])[1];
  }
  const runs = entry.data?.formattedTitle?.runs;
  const title = cleanText(
    Array.isArray(runs) ? runs.map((r) => r.text).join('') : entry.querySelector('.title')?.textContent || '',
    200,
  );
  return list && /^[A-Za-z0-9_-]{1,64}$/.test(list) && title ? { list, title } : null;
};
let lastLibrary = '';
const sendLibrary = () => {
  const seen = new Set();
  const library = [];
  for (const entry of document.querySelectorAll(`${SELECTORS.guide} ${SELECTORS.guideEntries}`)) {
    const p = playlist(entry);
    if (p && !seen.has(p.list) && library.length < MAX_LIBRARY) {
      seen.add(p.list);
      library.push(p);
    }
  }
  const key = JSON.stringify(library);
  if (key === lastLibrary) return;
  lastLibrary = key;
  window.__TAURI_INTERNALS__?.invoke('player_state', { state: JSON.stringify({ library }) }).catch(() => {});
};
let librarySettle = 0;
let watchedGuide = null;
const guideObserver = new MutationObserver(() => {
  clearTimeout(librarySettle);
  librarySettle = setTimeout(sendLibrary, LIBRARY_SETTLE_MS);
});
const watchGuide = () => {
  const guide = document.querySelector(SELECTORS.guide);
  if (!guide || guide === watchedGuide) return !!guide;
  guideObserver.disconnect();
  guideObserver.observe(guide, { childList: true, subtree: true });
  watchedGuide = guide;
  sendLibrary();
  return true;
};
for (const ms of GUIDE_TRIES_MS) setTimeout(() => watchedGuide?.isConnected || watchGuide(), ms);

// Whether an ad plays, for the other modules (`feathertune.ad`): `showing()` now, and `listen(f)` calls
// `f(showing)` when it changes (checked on the player's class changes and on every media event).
const adListeners = [];
let adNow = false;
const adCheck = () => {
  const now = adShowing();
  if (now === adNow) return;
  adNow = now;
  for (const f of adListeners) {
    try {
      f(now);
    } catch {}
  }
};
feathertune.ad = Object.freeze({ showing: adShowing, listen: (f) => void adListeners.push(f) });

// An ad starts or ends: the player's classes change (the media events may not say so by themselves).
const adObserver = new MutationObserver(() => {
  adCheck();
  if (video && adShowing() !== lastAd) send(video, true);
});
let watchedPlayer = null;
const watchPlayer = () => {
  const player = getPlayer();
  if (!player || player === watchedPlayer) return;
  adObserver.disconnect();
  adObserver.observe(player, { attributes: true, attributeFilter: ['class'] });
  watchedPlayer = player;
};

// A volume slider drag fires many volumechange events: send the last one once it settles.
let volumeSettle = 0;
const onMedia = (e) => {
  if (!(e.target instanceof HTMLVideoElement)) return;
  video = e.target;
  adCheck();
  if (e.type === 'loadedmetadata') {
    watchQueue();
    watchPlayer();
    watchGuide();
  }
  if (e.type === 'volumechange') {
    clearTimeout(volumeSettle);
    volumeSettle = setTimeout(() => send(video, false), VOLUME_SETTLE_MS);
    return;
  }
  send(video, e.type === 'seeked');
};

// Media events do not bubble, but they reach a capturing listener on the document, so this works
// for whatever <video> the page creates and needs no polling.
for (const type of ['play', 'pause', 'timeupdate', 'loadedmetadata', 'durationchange', 'seeked', 'volumechange']) {
  document.addEventListener(type, onMedia, true);
}

// The effects level (`[ui] effects`; Rust sends `{ mode }`: auto, full or light). Light is in force when
// the setting says so, or on auto when this tab session was judged slow; <html> then has
// `data-feathertune-light`, which the other modules read in their CSS (or through `perf.light()`).
// The judgement: `sample()` (the lyrics call it when their glide starts moving) times one window of
// animation frames, PERF.WINDOW_MS long after PERF.SKIP frames; a window with the page hidden or out
// of focus at any frame, or a gap over PERF.LOST_MS, does not count. A window is slow when its frames
// average over PERF.MEAN_MS or PERF.LONGS of them take over PERF.LONG_MS. Light once PERF.SLOW windows
// were slow and more than were fine (kept in sessionStorage, so a reload stays light; a new start of the
// app judges again); full, and no more windows this session, once PERF.OK were fine. Never back from
// light to full within a session. No frame or timer runs outside a window.
const PERF = { KEY: 'feathertune-effects-light', WINDOW_MS: 1200, SKIP: 3, MEAN_MS: 22, LONG_MS: 50, LONGS: 3, LOST_MS: 1000, SLOW: 3, OK: 8 };
const perf = { mode: 'auto', verdict: null, slow: 0, ok: 0, running: false, waiting: false };
try {
  if (sessionStorage.getItem(PERF.KEY) === '1') perf.verdict = 'light';
} catch {}
const perfLight = () => perf.mode === 'light' || (perf.mode === 'auto' && perf.verdict === 'light');
// Called when light comes into force (`perf.onLight`), for what is already running (the lyrics' pulses).
const perfListeners = [];
let perfWasLight = false;
const perfApply = () => {
  const root = document.documentElement;
  if (root) {
    const light = perfLight();
    root.toggleAttribute('data-feathertune-light', light);
    if (light && !perfWasLight) {
      for (const f of perfListeners) {
        try {
          f();
        } catch {}
      }
    }
    perfWasLight = light;
    return;
  }
  if (perf.waiting) return;
  perf.waiting = true;
  document.addEventListener(
    'readystatechange',
    () => {
      perf.waiting = false;
      perfApply();
    },
    { once: true },
  );
};
const perfJudge = (slow) => {
  if (slow) perf.slow++;
  else perf.ok++;
  if (perf.slow >= PERF.SLOW && perf.slow > perf.ok) {
    perf.verdict = 'light';
    try {
      sessionStorage.setItem(PERF.KEY, '1');
    } catch {}
    perfApply();
  } else if (perf.ok >= PERF.OK) {
    perf.verdict = 'full';
  }
};
const perfSample = () => {
  if (perf.running || perf.mode !== 'auto' || perf.verdict) return;
  perf.running = true;
  let frames = 0;
  let from = 0;
  let last = 0;
  let sum = 0;
  let count = 0;
  let long = 0;
  const step = (now) => {
    frames++;
    let lost = document.hidden || !document.hasFocus();
    if (frames > PERF.SKIP) {
      const dt = now - last;
      lost ||= dt > PERF.LOST_MS;
      sum += dt;
      count++;
      if (dt > PERF.LONG_MS) long++;
    } else {
      from = now;
    }
    last = now;
    if (lost) return void (perf.running = false);
    if (frames <= PERF.SKIP || now - from < PERF.WINDOW_MS) return void requestAnimationFrame(step);
    perf.running = false;
    if (count) perfJudge(sum / count > PERF.MEAN_MS || long >= PERF.LONGS);
  };
  requestAnimationFrame(step);
};
perfApply();
feathertune.perf = Object.freeze({
  set(data) {
    const mode = data?.mode;
    perf.mode = mode === 'full' || mode === 'light' ? mode : 'auto';
    perfApply();
  },
  light: perfLight,
  sample: perfSample,
  onLight: (f) => void perfListeners.push(f),
});
