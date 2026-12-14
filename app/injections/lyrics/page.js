// Synced lyrics. Rust sends { id, lines: [[ms, text, words?, end?, bg?], ...], estimated, translation?, credit }
// for the current track, or null (the track changed, or no source has any). `credit` is the line under the
// lyrics (sources, in the app's language). `end`: when the line stops being sung (0 or missing: when the
// next one starts); `bg`: background vocals sung with it, as words ([[ms, text], ...]) shown under it in a
// smaller type.
// `estimated`: the word times are a guess. `translation` has one text (or null) per line, shown under
// it in a smaller type; it lights with its line as a whole, never word by word. In the site's Lyrics tab the timed lines replace the site's own text
// and the lines being sung follow the <video> time. Lines overlap in fast songs and with echoes (a line
// starts before the one before it ends), so every line from its start to its end is lit at once (the last
// one to start always is); when a line has words ([[ms, text], ...]), they light up
// one by one in each lit line, each fading in over a share of its own length (fast words at once), and
// a one-shot timer wakes the page when the next word, line or end is due. Lines fade with their distance from
// the latest one (`data-d`), and a click on a line seeks the <video> to it. While the song plays and the
// window is in front, the list scrolls on its own, in time, on one smooth curve: the view rests on a line
// with time to spare and moves on to the next one around the switch (a little before and a little after),
// glides through lines too short to rest on (in a fast part the curve is averaged over a few lines, so the
// view flows at the part's pace instead of jerking with each line), and eases to a new place after a seek,
// a click or a manual scroll. The box glides as one transform animation that the compositor runs (see
// `start`), only while that is so; otherwise each new line scrolls smoothly to the middle. The box goes
// into the tab renderer showing the Lyrics page (there can be more than one, e.g. with an album page open), checked again when a
// `page-type` changes anywhere and on the video's time events. With no data the site's own lyrics are
// left alone. The page fetches nothing and calls nothing; lines are shown with textContent only.
// Also from Rust: a word `[ms, text, "#rrggbb"]` is named after a color and glows in it (lyric_colors);
// `voices` (0 first singer, 1 second, 2 group, one per line) name the singers; `look` is { size, align,
// glow, duets, effects, colors } from the settings. With `effects` (lyric_effects), the intro and breaks of at least
// GAP_MS show dots that fill up over the break (Web Animations on the song's clock). With `duets`, a duet
// is laid out by singer.
// `colors` (lyric_colors) also glows each verse in one of the album's colors. `romanized` has one text (or
// null) per line, shown under it like the translation; `beat` { bpm, first_ms } (lyric_pulse, from the
// track analysis) makes the sung line's glow breathe on the beat.
// A word's light, like a line's, is its opacity (style.css), so it fades on the compositor instead of
// painting the line's text again at every frame. With the light effects (core/page.js,
// `feathertune.perf`) fewer lines are layers and the glow does not pulse; `start` asks it to time the
// frames of each glide (`sample`), which is how a slow PC is told apart.
const TAB = 'ytmusic-tab-renderer#tab-renderer';
const LYRICS_PAGE = 'MUSIC_PAGE_TYPE_TRACK_LYRICS';
const PLAYER_PAGE = 'ytmusic-player-page';
const TAB_BUTTON = 'tp-yt-paper-tab';
const MAX_LINES = 2000;
const MAX_WORDS = 100;
const MAX_TRANSLATION_CHARS = 600;
const HEX = /^#[0-9a-f]{6}$/i;
const LOOKS = {
  size: ['small', 'medium', 'large'],
  align: ['left', 'center', 'right'],
  glow: ['off', 'normal', 'strong'],
};
// A break this long (the intro, the time between a line's end and the next one) shows its dots.
const GAP_MS = 4000;
// A new verse starts after a break this long (lyric_colors).
const VERSE_GAP_MS = 2000;
// The glow's pulse waits this long after its line lights, so the line's own fade-in shows first.
const PULSE_AFTER_MS = 600;
const MANUAL_SCROLL_MS = 4000;
// Lines and words change this much before their time.
const LEAD_MS = 250;
// A line stays lit this long after its last word (on the clock with the lead), so the word is heard
// before the line dims.
const LINGER_MS = 350;
// How many lines back from the latest one can still be sung.
const ACTIVE_SCAN = 8;
// A sung word fades in over this share of its length (at most the CSS duration).
const WORD_FADE = 0.4;
// After a seek, a click, a manual scroll or a resize, how fast the scroll catches up with the curve
// (seconds to cover about two thirds of the way); otherwise it is on the curve.
const FOLLOW_S = 0.25;
// The glide is a list of keyframes the compositor joins with straight lines: they are at most this far
// (CSS px) from the curve. Its clock is set back to the song's when they drift apart by more than DRIFT_MS.
const GLIDE_TOLERANCE_PX = 0.2;
const DRIFT_MS = 50;
// A song time this far from where the glide would have it is a jump (a seek): the glide starts again there.
const JUMP_MS = 1000;
// Where the view stays put for at least REST_MS (a line it rests on, the end of the song), the glide
// ends and holds its place, so the compositor makes no frames meanwhile; it starts again WAKE_MS before
// the view moves on.
const REST_MS = 500;
const WAKE_MS = 150;
// The move from one line to the next takes this share of the line that ends (at most the cap) and this
// share of the line that starts, so when a line ends the view is still a little short of the middle
// between the two. A line left with less rest than PARK_MIN_MS is passed through without stopping.
const MOVE_BEFORE = 0.4;
const MOVE_BEFORE_MAX_MS = 1600;
const MOVE_AFTER = 0.45;
const MOVE_AFTER_MAX_MS = 1800;
const PARK_MIN_MS = 600;
// In a fast part (lines less than DENSE_GAP_MS apart on average) the curve is averaged over a window of
// SMOOTH_LINES of those gaps (at most SMOOTH_MAX_MS), twice, so the view flows at the part's pace instead
// of speeding up and slowing down with each line; the window itself changes over SMOOTH_EASE_MS (at least
// half of SMOOTH_MAX_MS, so its edges only move forward and the view never turns back), and slower parts
// keep the curve as it is. The averaged curve is sampled every SAMPLE_MS.
const DENSE_GAP_MS = 1200;
const SMOOTH_LINES = 4;
const SMOOTH_MAX_MS = 3000;
const SMOOTH_EASE_MS = 2000;
const SAMPLE_MS = 20;

let lines = null; // [{ ms, text, words?, end, bg?, translation? }], sorted by ms
let ends = []; // when each line stops being sung (see `lineEnd`)
let keys = []; // [{ ms, i }]: the scroll curve passes the middle of line i at ms (see `curveAt`)
let radii = null; // per sample from `sampleStart`, half the averaging window in samples; null: no fast part
let sampleStart = 0;
let smooth = null; // the averaged curve at those samples, built when needed from the measured lines
let meta = { credit: '', estimated: false, look: null, beat: null };
let dots = []; // per line: the dots of a break (or null), and their animations while it is lit
let pulses = []; // per line: its glow's beat animation while it is lit (or null)
let box = null; // our container, first child of the tab renderer
let items = [];
let spans = []; // per line: { main: [span], bg: [span] }, the word elements
let current = -1; // the latest line to start
let active = []; // the lines lit now: the latest and those before it not yet over
let sungMain = []; // per line, the last word whose time has come (-1: none)
let sungBg = [];
let manualUntil = 0;
let keyYs = null; // precomputed curve key Y values (built alongside `centers`)
let keySlopes = null; // precomputed monotone cubic slopes per key
// Targeted observers: watch only the player page, its tab strip and the tab renderer(s) instead of
// observing all attribute changes across the entire document.body subtree.
let watchedPage = null;
let watchedTabs = null;
let watchedRenderers = new Set();
const observer = new MutationObserver((records) => {
  for (const r of records) {
    if (
      (r.attributeName !== 'disabled' && r.attributeName !== 'aria-disabled') ||
      r.target.matches?.(TAB_BUTTON)
    ) {
      refresh();
      return;
    }
  }
});
let bootstrapActive = false;
const bootstrapObserver = new MutationObserver(() => {
  if (!lines) {
    bootstrapObserver.disconnect();
    bootstrapActive = false;
    return;
  }
  if (document.querySelector(PLAYER_PAGE) && document.querySelector(TAB)) {
    refresh();
  }
});
const disconnectObservers = () => {
  observer.disconnect();
  watchedPage = null;
  watchedTabs = null;
  watchedRenderers.clear();
  if (bootstrapActive) {
    bootstrapObserver.disconnect();
    bootstrapActive = false;
  }
};
const ensureObservers = () => {
  const page = document.querySelector(PLAYER_PAGE);
  const tabs = page?.querySelector('tp-yt-paper-tabs') ?? null;
  const renderers = document.querySelectorAll(TAB);
  let needRebind =
    (watchedPage && !watchedPage.isConnected) ||
    (watchedTabs && !watchedTabs.isConnected) ||
    page !== watchedPage ||
    tabs !== watchedTabs ||
    renderers.length !== watchedRenderers.size;
  if (!needRebind) {
    for (const r of renderers) {
      if (!watchedRenderers.has(r)) {
        needRebind = true;
        break;
      }
    }
  }
  if (needRebind) {
    observer.disconnect();
    watchedPage = page;
    watchedTabs = tabs;
    watchedRenderers = new Set(renderers);
    if (page) observer.observe(page, { attributes: true, attributeFilter: ['player-page-open'] });
    if (tabs) observer.observe(tabs, { attributes: true, attributeFilter: ['disabled', 'aria-disabled'], subtree: true });
    for (const r of renderers) observer.observe(r, { attributes: true, attributeFilter: ['page-type'] });
  }
  const ready = !!page && !!tabs && renderers.length > 0;
  if (ready && bootstrapActive) {
    bootstrapObserver.disconnect();
    bootstrapActive = false;
  } else if (!ready && !bootstrapActive && document.body) {
    bootstrapObserver.observe(page || document.body, { childList: true, subtree: true });
    bootstrapActive = true;
  }
};
let centers = null; // middle of each line below the top of the box, measured when needed
let floor = 0; // the least middle of the view below the top of the box (see `center`)
let anim = null; // the box's glide along the curve (see `start`), while it follows the song
let animStart = 0; // the song time (with the lead) at the glide's time 0
let wakeAt = Infinity; // the song time (with the lead) the held glide starts again (see `start`)
let waking = 0; // its timer
let ownTop = 0; // the tab's scroll while the box glides; anything else moved it by hand
let pointing = 0; // timer: the pointer stopped moving over the box (see `build`)
const POINTER_IDLE_MS = 800;
const resizes = new ResizeObserver(() => {
  centers = smooth = keyYs = keySlopes = null;
  if (anim) start(media());
});
let timer = 0;
let due = -1; // the time (with the lead) the timer is set for

let cachedTab = null;
const tab = () => {
  if (cachedTab?.isConnected && isOpen(cachedTab)) return cachedTab;
  const openTab = document.querySelector(`${TAB}[page-type="${LYRICS_PAGE}"]`);
  if (openTab) return (cachedTab = openTab);
  if (cachedTab?.isConnected) return cachedTab;
  return (cachedTab = document.querySelector(TAB));
};
const isOpen = (t) => t.getAttribute('page-type') === LYRICS_PAGE;
let enabledButton = null;
const lyricsButton = () => {
  const tabs = [...document.querySelectorAll(`${PLAYER_PAGE} ${TAB_BUTTON}`)];
  if (!tabs.length) return null;
  return (
    tabs.find((t) =>
      /lyrics|letra|paroles|songtext|testo|letras|tekst/i.test(t.textContent),
    ) ?? tabs[1] ?? null
  );
};
// Enables the lyrics tab button when we have external lyrics, so the user can click it.
const enableTab = () => {
  if (!lines) return;
  const btn = lyricsButton();
  if (!btn) return;
  if (btn.disabled || btn.hasAttribute('disabled') || btn.getAttribute('aria-disabled') === 'true') {
    btn.disabled = false;
    btn.removeAttribute('disabled');
    btn.removeAttribute('aria-disabled');
    btn.classList.remove('iron-disabled');
    if (btn.style.pointerEvents === 'none') btn.style.pointerEvents = '';
    enabledButton = btn;
  }
};
// Resets the button if we enabled it for a track whose lyrics are now gone.
const disableTab = () => {
  if (enabledButton) {
    enabledButton.disabled = true;
    enabledButton.setAttribute('disabled', '');
    enabledButton.setAttribute('aria-disabled', 'true');
    enabledButton = null;
  }
};
// The song's time with the lead, on the track's clock (the video's goes on across a gapless queue; core).
const songMs = (video) => feathertune.clock.time(video) * 1000 + LEAD_MS;

const timed = (l) => Array.isArray(l) && Number.isFinite(l[0]) && l[0] >= 0 && typeof l[1] === 'string';
const word = (w) => timed(w) && (w[2] === undefined || (typeof w[2] === 'string' && HEX.test(w[2])));
const wordList = (w) => w === undefined || w === null || (Array.isArray(w) && w.length <= MAX_WORDS && w.every(word));
const perLine = (list, data, ok) => list === undefined || (Array.isArray(list) && list.length === data.lines.length && list.every(ok));
const looks = (look) =>
  look === undefined ||
  (!!look &&
    typeof look === 'object' &&
    Object.entries(LOOKS).every(([k, allowed]) => allowed.includes(look[k])) &&
    typeof look.effects === 'boolean' &&
    typeof look.colors === 'boolean' &&
    typeof look.duets === 'boolean');
const beats = (b) =>
  b === undefined ||
  (!!b && Number.isFinite(b.bpm) && b.bpm >= 40 && b.bpm <= 260 && Number.isFinite(b.first_ms) && b.first_ms >= 0);
const lineText = (t) => t === null || (typeof t === 'string' && t.length <= MAX_TRANSLATION_CHARS);

const valid = (data) =>
  !!data &&
  Array.isArray(data.lines) &&
  data.lines.length > 0 &&
  data.lines.length <= MAX_LINES &&
  data.lines.every(
    (l) =>
      timed(l) &&
      wordList(l[2]) &&
      (l[3] === undefined || (Number.isFinite(l[3]) && l[3] >= 0)) &&
      wordList(l[4]),
  ) &&
  perLine(data.translation, data, lineText) &&
  perLine(data.romanized, data, lineText) &&
  perLine(data.voices, data, (v) => v === 0 || v === 1 || v === 2) &&
  looks(data.look) &&
  beats(data.beat);

// Cancels active animations and strips compositor-layer attributes while the lyrics box is hidden.
const releaseHiddenState = () => {
  clearTimeout(timer);
  timer = 0;
  for (const a of pulses) a?.cancel();
  for (let i = 0; i < pulses.length; i++) pulses[i] = null;
  for (const d of dots) {
    if (!d?.anims) continue;
    for (const a of d.anims) a.cancel();
    d.anims = null;
  }
  for (const i of active) dim(i);
  active = [];
  if (current >= -1 && items.length) {
    const lo = Math.max(0, current - REACH - 1);
    const hi = Math.min(items.length - 1, current + REACH + 1);
    for (let i = lo; i <= hi; i++) delete items[i].dataset.d;
  }
  current = -1;
  centers = smooth = keyYs = keySlopes = null;
};

const clear = () => {
  lines = null;
  ends = [];
  keys = [];
  radii = smooth = keyYs = keySlopes = null;
  current = -1;
  active = [];
  sungMain = [];
  sungBg = [];
  spans = [];
  items = [];
  for (const d of dots) for (const a of d?.anims ?? []) a.cancel();
  dots = [];
  for (const a of pulses) a?.cancel();
  pulses = [];
  centers = null;
  clearTimeout(timer);
  timer = 0;
  resizes.disconnect();
  disconnectObservers();
  // The lines may come again for the same track (a translation, a better source, a setting): the view
  // keeps its place for the new box.
  stop();
  clearTimeout(pointing);
  box?.remove();
  box = null;
  for (const t of document.querySelectorAll('[data-feathertune-lyrics]')) t.removeAttribute('data-feathertune-lyrics');
  document.documentElement.removeAttribute('data-feathertune-lyrics-open');
  disableTab();
};

const build = () => {
  box = document.createElement('div');
  box.id = 'feathertune-lyrics';
  box.classList.toggle('ft-estimated', meta.estimated);
  const look = meta.look ?? {
    size: 'medium',
    align: 'left',
    glow: 'normal',
    duets: false,
    effects: false,
    colors: false,
  };
  box.classList.add(`ft-size-${look.size}`, `ft-align-${look.align}`, `ft-glow-${look.glow}`);
  box.classList.toggle('ft-duets', look.duets && lines.some((l) => l.voice));
  // With the colors, each verse (lines between two breaks of at least VERSE_GAP_MS) glows in the next of the
  // album's colors (`data-s`, 1 to 4; theme/page.js sets them).
  let verse = 1;
  // The pointer's hover is not updated under content the compositor moves, so while the box glides a line
  // shows it only while the pointer moves (style.css); a still pointer would leave it on a line gliding away.
  const point = () => {
    box.classList.add('ft-pointing');
    clearTimeout(pointing);
    pointing = setTimeout(() => box?.classList.remove('ft-pointing'), POINTER_IDLE_MS);
  };
  box.addEventListener('mousemove', point, { passive: true });
  box.addEventListener('mouseleave', () => box.classList.remove('ft-pointing'));
  box.addEventListener('wheel', onManual, { passive: true });
  box.addEventListener('touchmove', onManual, { passive: true });
  spans = [];
  dots = lines.map(() => null);
  pulses = lines.map(() => null);
  items = lines.map((l, i) => {
    const el = document.createElement('p');
    el.className = l.text ? 'ft-line' : 'ft-line ft-gap';
    if (l.voice) el.classList.add(`ft-v${l.voice}`);
    if (look.colors) {
      if (i > 0 && (!l.text || l.ms - ends[i - 1] >= VERSE_GAP_MS) && lines[i - 1].text) verse = (verse % 4) + 1;
      el.dataset.s = String(verse);
    }
    // The glow is a copy of the text on a layer of its own (style.css).
    el.dataset.text = l.text;
    const own = { main: [], bg: [] };
    // Each word fades in over a share of its own length; the last one ends with the line. A word named
    // after a color carries it (`--ft-hue`) and a copy of itself for its own glow (style.css). Every word
    // is `ft-w`: its light is its opacity (style.css), which the compositor fades.
    const wordSpans = (parent, words) =>
      words.map((w, j) => {
        const span = document.createElement('span');
        span.className = 'ft-w';
        span.textContent = w.text;
        const end = words[j + 1]?.ms ?? ends[i];
        if (end > w.ms) span.style.setProperty('--ft-word', `${Math.round((end - w.ms) * WORD_FADE)}ms`);
        if (w.color) {
          span.classList.add('ft-hue');
          span.style.setProperty('--ft-hue', w.color);
          span.dataset.text = w.text.trim();
        }
        parent.append(span);
        return span;
      });
    if (l.words) {
      el.classList.add('ft-words');
      own.main = wordSpans(el, l.words);
    } else {
      el.append(l.text);
    }
    if (!l.text && look.effects && ends[i] - l.ms >= GAP_MS) {
      const holder = document.createElement('span');
      holder.className = 'ft-dots';
      const list = [0, 1, 2].map(() => holder.appendChild(document.createElement('i')));
      el.append(holder);
      dots[i] = { list, anims: null };
    }
    // The line's time, shown while the pointer is over it (style.css).
    if (l.text) {
      const time = document.createElement('span');
      time.className = 'ft-time';
      const s = Math.floor(l.ms / 1000);
      time.textContent = `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
      el.append(time);
    }
    if (l.bg) {
      const bg = document.createElement('span');
      bg.className = 'ft-bg';
      own.bg = wordSpans(bg, l.bg);
      el.append(bg);
    }
    spans.push(own);
    if (l.romanized) {
      const ro = document.createElement('span');
      ro.className = 'ft-ro';
      ro.textContent = l.romanized;
      el.append(ro);
    }
    if (l.translation) {
      const tr = document.createElement('span');
      tr.className = 'ft-tr';
      tr.textContent = l.translation;
      el.append(tr);
    }
    box.append(el);
    return el;
  });
  const credit = document.createElement('p');
  credit.className = 'ft-credit';
  credit.textContent = meta.credit;
  box.append(credit);
  current = -1;
  active = [];
  sungMain = lines.map(() => -1);
  sungBg = lines.map(() => -1);
  centers = smooth = keyYs = keySlopes = null;
  resizes.observe(box);
};

// Puts the box in the tab renderer and shows it only while the Lyrics tab is open and visible.
// Defers building hundreds/thousands of line/word DOM nodes while the Lyrics tab is closed or hidden.
const refresh = () => {
  if (!lines) return;
  ensureObservers();
  enableTab();
  const t = tab();
  if (!t) return;
  const open = isOpen(t);
  if (!open || document.hidden) {
    if (box) {
      stop();
      const wasHidden = box.hidden;
      box.hidden = true;
      if (!wasHidden) releaseHiddenState();
    }
    t.toggleAttribute('data-feathertune-lyrics', false);
    document.documentElement.toggleAttribute('data-feathertune-lyrics-open', false);
    return;
  }
  if (!box) build();
  // Before the box moves, so its place goes into the scroll of the tab it is in.
  if (box.parentNode !== t) {
    stop();
    box.parentElement?.removeAttribute('data-feathertune-lyrics');
    t.prepend(box);
  }
  box.hidden = false;
  t.toggleAttribute('data-feathertune-lyrics', true);
  // Other modules ease off while our lyrics show (ambient/style.css).
  document.documentElement.toggleAttribute('data-feathertune-lyrics-open', true);
  follow();
  sync(media(), true);
};

// The last entry (line or word) whose time has come.
const indexAt = (list, ms) => {
  let lo = 0;
  let hi = list.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (list[mid].ms <= ms) {
      found = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return found;
};

// When line `i` stops being sung: its own end, else when the next one starts (never before its last word).
const lineEnd = (i, list = lines) => {
  const l = list[i];
  const lastWord = Math.max(l.words?.at(-1)?.ms ?? 0, l.bg?.at(-1)?.ms ?? 0);
  const end = l.end > l.ms ? l.end : (list[i + 1]?.ms ?? l.ms + 4000);
  return Math.max(end, lastWord + 100);
};

// Moves the lit words of one line (`spans`) from the word `from` to the word `to`.
const toggleWords = (list, from, to) => {
  for (let i = Math.min(from, to) + 1; i <= Math.max(from, to); i++) list[i]?.classList.toggle('ft-sung', i <= to);
};

// Lights the words of line `i` up to the time (only the spans that change).
const singWords = (i, ms) => {
  const l = lines[i];
  if (l.words) {
    const index = indexAt(l.words, ms);
    if (index !== sungMain[i]) {
      toggleWords(spans[i].main, sungMain[i], index);
      sungMain[i] = index;
    }
  }
  if (l.bg) {
    const index = indexAt(l.bg, ms);
    if (index !== sungBg[i]) {
      toggleWords(spans[i].bg, sungBg[i], index);
      sungBg[i] = index;
    }
  }
};

// The lines lit at `ms` (with `index` the latest to start): the latest one, kept lit until the next
// starts, and the ones before it still being sung.
const activeAt = (ms, index) => {
  const out = [];
  for (let i = Math.max(0, index - ACTIVE_SCAN); i <= index; i++) {
    if (i === index || ms < ends[i] + LINGER_MS) out.push(i);
  }
  return out;
};

// The dots of break `i` fill one after another over it, as Web Animations on the song's clock: started when
// the break lights, set to the song's time (and paused with it) at each `sync`, cancelled when it dims.
const DOT_FRAMES = [
  { opacity: 0.25, transform: 'scale(0.7)' },
  { opacity: 1, transform: 'scale(1)' },
];
// Keeps an animation of line `i` on the song's clock: its time is the song's since the line started, and
// it runs, pauses and changes rate with the video. It is set back only past `drift` ms apart: every set is
// a jump on screen.
const onClock = (a, video, i, ms, drift = DRIFT_MS) => {
  const running = !video.paused && video.playbackRate > 0 && !document.hidden && document.hasFocus();
  if (running && a.playbackRate !== video.playbackRate) a.playbackRate = video.playbackRate;
  if (running && a.playState === 'paused') a.play();
  if (!running && a.playState === 'running') a.pause();
  if (Math.abs((a.currentTime ?? 0) - (ms - lines[i].ms)) > drift) a.currentTime = ms - lines[i].ms;
};

const dotsAt = (i, video, ms) => {
  const d = dots[i];
  if (!d) return;
  const third = (ends[i] - lines[i].ms) / 3;
  d.anims ??= d.list.map((dot, k) => dot.animate(DOT_FRAMES, { duration: third, delay: k * third, fill: 'both' }));
  for (const a of d.anims) onClock(a, video, i, ms);
};

// The glow of a lit line breathes on the beat (lyric_pulse, with the track's measured tempo): its opacity
// eases down over each beat from its peak on it, from PULSE_AFTER_MS after the line lit (before that and
// once it dims, the line's own transition shows). Only at the normal rate, where the beat is the song's.
// Each beat ends where the next starts (a dip and a rise back, no jump from low to full: that read as the
// glow flickering), and the clock is set back only past PULSE_DRIFT_MS, since the beat's place is not
// sharper than that and every set was a jump in the glow at a word.
// The dip is shallow and the clock is set back only past a third of a second: a deeper dip and a tighter
// clock (0.7 and 150 ms until 1.1.0) read as the glow twinkling.
const PULSE_FRAMES = [
  { opacity: 1, easing: 'ease-in-out' },
  { opacity: 0.88, offset: 0.5, easing: 'ease-in-out' },
  { opacity: 1 },
];
const PULSE_DRIFT_MS = 300;
const pulseAt = (i, video, ms) => {
  const b = meta.beat;
  // Not with the light effects or while hidden/unfocused: a pulse keeps the compositor drawing every frame.
  const light = feathertune.perf?.light() === true;
  if (
    !b ||
    light ||
    !lines[i].text ||
    video.playbackRate !== 1 ||
    meta.look?.glow === 'off' ||
    document.hidden ||
    !document.hasFocus()
  ) {
    pulses[i]?.cancel();
    pulses[i] = null;
    return;
  }
  // Its time is the song's since the line started; the delay puts the beats where the song's are.
  const start = lines[i].ms + PULSE_AFTER_MS;
  const delay = PULSE_AFTER_MS + ((((b.first - start) % b.period) + b.period) % b.period);
  pulses[i] ??= items[i].animate(PULSE_FRAMES, {
    duration: b.period,
    delay,
    iterations: Infinity,
    pseudoElement: '::before',
  });
  onClock(pulses[i], video, i, ms, PULSE_DRIFT_MS);
};
// Light effects coming on mid-song stop the running pulses now, not at the line's next update.
feathertune.perf?.onLight?.(() => {
  for (const a of pulses) a?.cancel();
  pulses = pulses.map(() => null);
});

const dim = (i) => {
  for (const a of dots[i]?.anims ?? []) a.cancel();
  if (dots[i]) dots[i].anims = null;
  pulses[i]?.cancel();
  pulses[i] = null;
  items[i].classList.remove('ft-current');
  toggleWords(spans[i].main, sungMain[i], -1);
  toggleWords(spans[i].bg, sungBg[i], -1);
  sungMain[i] = sungBg[i] = -1;
};

const light = (next) => {
  if (next.length === active.length && next.every((i, k) => i === active[k])) return;
  for (const i of active) if (!next.includes(i)) dim(i);
  for (const i of next) if (!active.includes(i)) items[i].classList.add('ft-current');
  active = next;
};

// Distance from the current line (0 to REACH; farther lines keep the default look). style.css fades the
// lines up to 4 away (and immersive themes style up to 4), while only current + immediate neighbors hold
// promoted compositor layers and glow textures. Only the lines around the old and new current are touched.
const REACH = 5;
const fade = (from, to) => {
  const near = new Set();
  for (const center of [from, to]) {
    for (let i = Math.max(0, center - REACH - 1); i <= Math.min(items.length - 1, center + REACH + 1); i++) near.add(i);
  }
  for (const i of near) {
    const d = Math.abs(i - to);
    if (d > REACH) delete items[i].dataset.d;
    else items[i].dataset.d = String(d);
  }
};

// Wakes `sync` when the next word, line start or line end is due (`ms`: now, with the lead), so words
// light on time without a frame loop, also while the window is shown but not in front. One timer, set
// only while playing and shown; it is set again only when what is due next changes (or `force`).
const arm = (video, ms, force) => {
  let next = lines[current + 1]?.ms ?? Infinity;
  for (const i of active) {
    next = Math.min(next, lines[i].words?.[sungMain[i] + 1]?.ms ?? Infinity, lines[i].bg?.[sungBg[i] + 1]?.ms ?? Infinity);
    if (i !== current) next = Math.min(next, ends[i] + LINGER_MS);
  }
  if (!Number.isFinite(next) || video.paused || document.hidden || !(video.playbackRate > 0)) {
    clearTimeout(timer);
    timer = 0;
    return;
  }
  if (timer && next === due && !force) return;
  clearTimeout(timer);
  due = next;
  timer = setTimeout(
    () => {
      timer = 0;
      sync(video, false);
    },
    Math.max(0, next - ms) / video.playbackRate + 1,
  );
};

const sync = (video, force) => {
  if (!lines || !box || box.hidden || document.hidden || !video) return;
  const ms = songMs(video);
  const index = indexAt(lines, ms);
  light(activeAt(ms, index));
  for (const i of active) {
    singWords(i, ms);
    dotsAt(i, video, ms);
    pulseAt(i, video, ms);
  }
  if (index === current && !force) {
    arm(video, ms, false);
    return;
  }
  const before = current;
  current = index;
  fade(before, index);
  arm(video, ms, true);
  // Before the first line (also after a seek back to before it) the view goes to the first one.
  const shownLine = Math.max(index, 0);
  if (!items[shownLine]) return;
  const t = tab();
  if (anim || !t || Date.now() < manualUntil) return;
  const top = box.getBoundingClientRect().top - t.getBoundingClientRect().top + t.scrollTop;
  t.scrollTo({
    top: top + center(shownLine) - t.clientHeight / 2,
    behavior: document.hasFocus() ? 'smooth' : 'instant',
  });
};

// Lines scale about their vertical middle and the box moves as a whole, so these hold while either runs.
// With them goes `floor`: the middle of the view (below the top of the box) with the tab scrolled to its
// top, which the view never goes above, so the first lines are seen from there instead of centered under
// an empty half of the tab.
const center = (i) => {
  if (!centers) {
    const top = box.getBoundingClientRect().top;
    centers = items.map((el) => {
      const r = el.getBoundingClientRect();
      return r.top - top + r.height / 2;
    });
    const t = box.parentNode;
    floor =
      t instanceof Element ? t.clientHeight / 2 - (top - shown() - t.getBoundingClientRect().top + t.scrollTop) : 0;
    smooth = keyYs = keySlopes = null;
  }
  return centers[i] ?? 0;
};

// The keys of the scroll curve. The view arrives on line k a share of it after it starts (capped; line 0
// from its start) and leaves it a share of it before the next one (capped), so the move from one line
// to the next spans the switch. A line with at least PARK_MIN_MS between the two gets both keys and the
// view rests on it; a shorter one gets one key in the middle and the view glides through it.
const buildKeys = () => {
  keys = [];
  keyYs = keySlopes = null;
  const add = (ms, i) => {
    while (keys.length && keys[keys.length - 1].ms >= ms) keys.pop();
    keys.push({ ms, i });
  };
  lines.forEach((l, k) => {
    const next = lines[k + 1];
    const len = next ? next.ms - l.ms : MOVE_AFTER_MAX_MS;
    const arrive = k === 0 ? l.ms : l.ms + Math.min(MOVE_AFTER_MAX_MS, len * MOVE_AFTER);
    if (!next) return add(arrive, k);
    const leave = next.ms - Math.min(MOVE_BEFORE_MAX_MS, len * MOVE_BEFORE);
    if (leave - arrive >= PARK_MIN_MS) {
      add(arrive, k);
      add(leave, k);
    } else {
      add((arrive + leave) / 2, k);
    }
  });
  buildRadii();
};

// At each sample `s`, the mean of `src` from `r[s]` samples before it to `r[s]` after (a narrower window
// near the ends, so it stays centered).
const average = (src, r) => {
  const n = src.length;
  const sums = new Float64Array(n + 1);
  for (let s = 0; s < n; s++) sums[s + 1] = sums[s] + src[s];
  const out = new Float64Array(n);
  for (let s = 0; s < n; s++) {
    const h = Math.min(r[s], s, n - 1 - s);
    out[s] = (sums[s + h + 1] - sums[s - h]) / (2 * h + 1);
  }
  return out;
};

// The averaging window at each sample, from the mean gap of the lines around it (see DENSE_GAP_MS).
const buildRadii = () => {
  radii = smooth = null;
  const n = lines.length;
  if (!keys.length) return;
  sampleStart = keys[0].ms - SMOOTH_MAX_MS;
  const count = Math.ceil((keys[keys.length - 1].ms + SMOOTH_MAX_MS - sampleStart) / SAMPLE_MS) + 1;
  const widths = new Float64Array(count);
  let dense = false;
  let lineIdx = 0;
  for (let s = 0; s < count; s++) {
    const t = sampleStart + s * SAMPLE_MS;
    while (lineIdx + 1 < n && lines[lineIdx + 1].ms <= t) lineIdx++;
    const i = lines[0].ms <= t ? lineIdx : 0;
    const a = Math.max(0, i - 2);
    const b = Math.min(n - 1, i + 2);
    const gap = b > a ? (lines[b].ms - lines[a].ms) / (b - a) : Infinity;
    if (gap < DENSE_GAP_MS) {
      widths[s] = Math.min(SMOOTH_MAX_MS, gap * SMOOTH_LINES);
      dense = true;
    }
  }
  if (!dense) return;
  const ease = new Uint32Array(count).fill(Math.round(SMOOTH_EASE_MS / 2 / SAMPLE_MS));
  radii = Uint32Array.from(average(widths, ease), (w) => Math.round(w / 2 / SAMPLE_MS));
};

// Precomputes key Y coordinates and monotone cubic slopes once per layout measurement so curve
// sampling is O(1) without redundant binary searches or repeated secant/slope calculations.
const ensureCurve = () => {
  const n = keys.length;
  if (!n) return false;
  if (!centers) center(0);
  if (keyYs && keySlopes && keyYs.length === n) return true;
  const ys = new Float64Array(n);
  for (let j = 0; j < n; j++) ys[j] = Math.max(centers[keys[j].i] ?? 0, floor);
  const slopes = new Float64Array(n);
  if (n > 2) {
    let h0 = keys[1].ms - keys[0].ms;
    let d0 = (ys[1] - ys[0]) / h0;
    for (let j = 1; j < n - 1; j++) {
      const h1 = keys[j + 1].ms - keys[j].ms;
      const d1 = (ys[j + 1] - ys[j]) / h1;
      if (d0 * d1 > 0) {
        slopes[j] = (3 * (h0 + h1)) / ((2 * h1 + h0) / d0 + (h1 + 2 * h0) / d1);
      }
      h0 = h1;
      d0 = d1;
    }
  }
  keyYs = ys;
  keySlopes = slopes;
  return true;
};

const evalCurveSegment = (j, ms) => {
  const h = keys[j + 1].ms - keys[j].ms;
  const s = (ms - keys[j].ms) / h;
  const s2 = s * s;
  const s3 = s2 * s;
  return (
    (2 * s3 - 3 * s2 + 1) * keyYs[j] +
    (s3 - 2 * s2 + s) * h * keySlopes[j] +
    (3 * s2 - 2 * s3) * keyYs[j + 1] +
    (s3 - s2) * h * keySlopes[j + 1]
  );
};

// The curve through the keys at `ms`, smooth in place and speed, so the view never stops between lines
// it has no time to rest on.
const curveAt = (ms) => {
  const n = keys.length;
  if (!n || !ensureCurve()) return center(0);
  if (ms <= keys[0].ms) return keyYs[0];
  if (ms >= keys[n - 1].ms) return keyYs[n - 1];
  return evalCurveSegment(indexAt(keys, ms), ms);
};

// Where the middle of the view should be at `ms`: the curve, averaged in fast parts (see `buildRadii`).
const goal = (ms) => {
  if (!radii) return curveAt(ms);
  if (!ensureCurve()) return center(0);
  if (!smooth) {
    const n = keys.length;
    const count = radii.length;
    const raw = new Float64Array(count);
    let j = 0;
    const firstMs = keys[0].ms;
    const lastMs = keys[n - 1].ms;
    for (let s = 0; s < count; s++) {
      const t = sampleStart + s * SAMPLE_MS;
      if (t <= firstMs) {
        raw[s] = keyYs[0];
      } else if (t >= lastMs) {
        raw[s] = keyYs[n - 1];
      } else {
        while (j + 1 < n - 1 && keys[j + 1].ms <= t) j++;
        raw[s] = evalCurveSegment(j, t);
      }
    }
    smooth = average(average(raw, radii), radii);
  }
  const f = (ms - sampleStart) / SAMPLE_MS;
  if (f <= 0) return smooth[0];
  if (f >= smooth.length - 1) return smooth[smooth.length - 1];
  const s = Math.floor(f);
  return smooth[s] + (smooth[s + 1] - smooth[s]) * (f - s);
};

const media = () => feathertune.dom?.video?.() ?? document.querySelector('video');
// `feathertune.covered`: the stage (injections/stage/) covers the site, so nothing here is seen.
const canRun = (v) =>
  !!lines &&
  !!box &&
  box.isConnected &&
  !box.hidden &&
  !!v &&
  !v.paused &&
  !document.hidden &&
  document.hasFocus() &&
  !feathertune.covered;

// The indices of the samples `ys` (SAMPLE_MS apart) that straight lines must join to stay within
// GLIDE_TOLERANCE_PX of every sample: each line goes on while one slope still fits all the samples it
// passes (a cone narrowed at each one).
const corners = (ys) => {
  const out = [0];
  let a = 0;
  let lo = -Infinity;
  let hi = Infinity;
  for (let k = 1; k < ys.length; k++) {
    let dt = k - a;
    if ((ys[k] - ys[a]) / dt < lo || (ys[k] - ys[a]) / dt > hi) {
      a = k - 1;
      out.push(a);
      dt = 1;
      lo = -Infinity;
      hi = Infinity;
    }
    lo = Math.max(lo, (ys[k] - GLIDE_TOLERANCE_PX - ys[a]) / dt);
    hi = Math.min(hi, (ys[k] + GLIDE_TOLERANCE_PX - ys[a]) / dt);
  }
  if (ys.length > 1) out.push(ys.length - 1);
  return out;
};

// The samples `at(0)` to `at(count - 1)`, taken only up to the end of their first stretch that stays
// within GLIDE_TOLERANCE_PX of one place for at least REST_MS (nothing after it is used): { ys, rest },
// with `rest` that stretch as { from, to } (sample indices; `to` is null when it lasts to the end), or null.
const restIn = (count, at) => {
  const least = Math.ceil(REST_MS / SAMPLE_MS);
  const ys = [at(0)];
  let a = 0;
  for (let k = 1; k < count; k++) {
    ys.push(at(k));
    if (Math.abs(ys[k] - ys[a]) > GLIDE_TOLERANCE_PX) {
      if (k - a > least) return { ys, rest: { from: a, to: k - 1 } };
      a = k;
    }
  }
  return { ys, rest: count - 1 - a >= least ? { from: a, to: null } : null };
};

// How far the box is moved now (its glide, or none).
const shown = () => {
  const m = getComputedStyle(box).transform;
  return m && m !== 'none' ? new DOMMatrixReadOnly(m).m42 : 0;
};

// The box glides along the curve as a transform animation from the song's time now to where the view
// next rests (or the song's end), so the compositor moves it on its own clock: a busy page no longer
// drops its frames, and the tab's scroll (and the site's scroll listeners) stay still meanwhile. While
// the view rests the glide holds its last place and nothing runs; it is started again just before the
// view moves on (`wake`). It starts where the box is now and eases onto the curve (FOLLOW_S), and its
// clock follows the song's (rate, drift; see `align`). Started again after a seek, a resize or a manual
// scroll.
const start = (v) => {
  const t = tab();
  if (!t || !canRun(v)) return;
  const from = anim ? shown() : 0;
  anim?.cancel();
  anim = null;
  const viewH = t.clientHeight;
  if (!viewH) return;
  t.scrollTop = t.scrollTop; // ends a smooth scroll of `sync` still under way
  const rel = box.getBoundingClientRect().top - t.getBoundingClientRect().top;
  const ms0 = songMs(v);
  const onCurve = (ms) => viewH / 2 - rel - goal(ms);
  const gap = from - onCurve(ms0);
  const curveEnd = radii ? sampleStart + (smooth?.length ?? radii.length) * SAMPLE_MS : keys[keys.length - 1].ms;
  const easeEnd = Math.abs(gap) > GLIDE_TOLERANCE_PX ? ms0 + FOLLOW_S * 1000 * Math.log(Math.abs(gap) / 0.05) : ms0;
  const count = Math.max(2, Math.ceil((Math.max(curveEnd, easeEnd) - ms0) / SAMPLE_MS) + 1);
  // Up to where the view first rests, which the glide then holds (fill) until `wake`.
  const { ys, rest } = restIn(count, (s) => {
    const ms = ms0 + s * SAMPLE_MS;
    return onCurve(ms) + gap * Math.exp(-(ms - ms0) / (FOLLOW_S * 1000));
  });
  const last = Math.max(1, rest ? rest.from : count - 1);
  const frames = corners(ys.slice(0, last + 1)).map((s) => ({
    offset: s / last,
    transform: `translateY(${ys[s].toFixed(2)}px)`,
  }));
  anim = box.animate(frames, { duration: last * SAMPLE_MS, fill: 'forwards' });
  box.classList.add('ft-gliding');
  anim.playbackRate = v.playbackRate;
  animStart = ms0;
  wakeAt = rest?.to != null ? ms0 + rest.to * SAMPLE_MS - WAKE_MS : Infinity;
  wake(v);
  ownTop = t.scrollTop;
  anim.ready.then(() => align(v)).catch(() => {});
  // The frames of a glide tell whether this PC keeps up (the automatic effects level, core/page.js).
  feathertune.perf?.sample();
};

// Starts the held glide again at `wakeAt` (on the song's clock and rate).
const wake = (v) => {
  clearTimeout(waking);
  waking = 0;
  if (!Number.isFinite(wakeAt) || !(v.playbackRate > 0)) return;
  waking = setTimeout(
    () => {
      waking = 0;
      if (anim) start(v);
    },
    Math.max(0, wakeAt - songMs(v)) / v.playbackRate,
  );
};

// Sets the glide's clock back to the song's when they drift apart (the rate follows the song's too).
// Past its end it holds its place, so only a clock behind that is set.
const align = (v) => {
  if (!anim) return;
  const ms = songMs(v);
  const end = anim.effect.getComputedTiming().endTime;
  const want = Math.min(ms - animStart, end);
  const off = Math.abs((anim.currentTime ?? 0) - want);
  // The song jumped out of what this glide covers (it only goes up to where the view next rests).
  if (canRun(v) && (off > JUMP_MS || ms - wakeAt > JUMP_MS)) return start(v);
  if (anim.playbackRate !== v.playbackRate) {
    anim.playbackRate = v.playbackRate;
    wake(v);
  }
  if (off > DRIFT_MS) anim.currentTime = want;
};

// Ends the glide, leaving the view where it is: what the box was moved goes into the tab's scroll (the
// tab keeps it as if the box had been scrolled, also when the box then hides or is rebuilt).
const stop = () => {
  clearTimeout(waking);
  waking = 0;
  if (!anim) return;
  const moved = shown();
  anim.cancel();
  anim = null;
  box.classList.remove('ft-gliding');
  const t = box.parentNode;
  if (t instanceof Element) {
    t.scrollTop -= moved;
    ownTop = t.scrollTop;
  }
};

// Glides while there is something to follow (the song plays, the tab is shown and in front, no manual
// scroll); otherwise the view stays and `sync` scrolls each new line to the middle.
const follow = () => {
  const v = media();
  if (!canRun(v) || Date.now() < manualUntil) return stop();
  if (anim) align(v);
  else start(v);
};

const onManual = () => {
  manualUntil = Date.now() + MANUAL_SCROLL_MS;
  stop();
};

// A click on a line seeks to it. Heard on the document while capturing, so nothing in the site can take it
// first. A press can begin and end on different elements, since the lines glide under the pointer (the
// click's target is then the box): the line pressed counts. The line may also be under something of the
// player page, which is not a control.
const CONTROLS = 'a, button, input, [role="button"], [role="tab"], [role="slider"], tp-yt-paper-tab';
const lineAt = (e) => {
  if (!lines || !box?.isConnected || box.hidden || feathertune.covered || !(e.target instanceof Element)) return -1;
  if (!box.contains(e.target) && (!e.target.closest(PLAYER_PAGE) || e.target.closest(CONTROLS))) return -1;
  const el = document.elementsFromPoint(e.clientX, e.clientY).find((n) => box.contains(n) && n.closest('.ft-line'));
  return items.indexOf(el?.closest('.ft-line') ?? null);
};
const PRESS_PX = 8;
let press = null; // the line under the last press, and where
document.addEventListener(
  'pointerdown',
  (e) => {
    press = e.button === 0 ? { item: items[lineAt(e)], x: e.clientX, y: e.clientY } : null;
  },
  true,
);
document.addEventListener(
  'click',
  (e) => {
    const p = press;
    press = null;
    if (!p?.item || Math.hypot(e.clientX - p.x, e.clientY - p.y) > PRESS_PX) return;
    const index = items.indexOf(p.item);
    const video = media();
    if (index < 0 || !lines?.[index].text || !video) return;
    manualUntil = 0;
    feathertune.clock.seek(video, lines[index].ms / 1000);
    follow();
    sync(video, true);
  },
  true,
);

// Media events do not bubble, but a capturing listener on the document gets them (same as the bridge).
const onTime = (e) => {
  if (!lines || document.hidden || !(e.target instanceof HTMLVideoElement)) return;
  const t = tab();
  if (!t) return;
  const open = isOpen(t);
  if (!open) {
    if (box && !box.hidden) refresh();
    return;
  }
  if (!box || box.parentNode !== t || box.hidden) {
    refresh();
    return;
  }
  if (e.type === 'seeked' && anim) start(e.target);
  follow();
  if (e.type === 'ratechange') {
    clearTimeout(timer);
    timer = 0;
  }
  sync(e.target, e.type === 'seeked');
};
const onVisibility = (e) => {
  if (!document.hidden && lines && (!box || box.hidden)) {
    refresh();
  }
  follow();
  if (document.hidden || !document.hasFocus()) {
    for (const a of pulses) a?.cancel();
    pulses = pulses.map(() => null);
    for (const d of dots) {
      for (const a of d?.anims ?? []) {
        if (document.hidden) a.cancel();
        else a.pause();
      }
      if (document.hidden && d) d.anims = null;
    }
    if (document.hidden) {
      clearTimeout(timer);
      timer = 0;
    }
    return;
  }
  const v = media();
  if (v) sync(v, e?.type === 'visibilitychange');
};

for (const type of ['timeupdate', 'seeked', 'play', 'pause', 'ratechange']) {
  document.addEventListener(type, onTime, true);
}
window.addEventListener('focus', onVisibility);
window.addEventListener('blur', onVisibility);
document.addEventListener('visibilitychange', onVisibility);
// A scroll of the tab while the box glides is a manual one (the scrollbar, keys); scroll events do not
// bubble, so this listens while capturing.
document.addEventListener(
  'scroll',
  (e) => {
    if (anim && e.target === box?.parentNode && Math.abs(e.target.scrollTop - ownTop) > 1) onManual();
  },
  true,
);

// The Lyrics tab's font (`[lyrics] font`, fonts.rs): { name, data } with the file's bytes in base64, or null
// for the site's own. Loaded with the FontFace API, so the page fetches nothing; one weight range covers
// every weight the lyrics use (no synthetic bold).
let lyricsFace = null;
feathertune.lyricsFont = Object.freeze({
  set(data) {
    if (lyricsFace) document.fonts.delete(lyricsFace);
    lyricsFace = null;
    document.documentElement.removeAttribute('data-feathertune-font');
    if (!data || typeof data.data !== 'string') return;
    try {
      const bytes = Uint8Array.from(atob(data.data), (c) => c.charCodeAt(0));
      const face = new FontFace('feathertune-lyrics', bytes.buffer, { weight: '100 900' });
      lyricsFace = face;
      face
        .load()
        .then(() => {
          if (lyricsFace !== face) return;
          document.fonts.add(face);
          document.documentElement.setAttribute('data-feathertune-font', '');
        })
        .catch((e) => console.warn('feathertune: the lyrics font did not load', e));
    } catch (e) {
      console.warn('feathertune: the lyrics font did not load', e);
    }
  },
});

feathertune.onGc?.(() => {
  if (document.hidden || !box || box.hidden) {
    centers = smooth = keyYs = keySlopes = null;
  }
});

feathertune.lyrics = Object.freeze({
  relayout() {
    if (!lines || !box) return;
    stop();
    centers = smooth = keyYs = keySlopes = null;
    const v = media();
    if (v) {
      follow();
      sync(v, true);
    }
  },
  set(data) {
    const was = box?.parentNode;
    clear();
    // The lines went (a new track, game mode): the tab goes back to its top, where the site's own lyrics
    // and the next lines start, instead of where the glide left it.
    if (!valid(data)) {
      if (was instanceof Element) was.scrollTop = 0;
      return;
    }
    meta = {
      credit: typeof data.credit === 'string' ? data.credit.slice(0, 160) : '',
      estimated: data.estimated === true,
      look: data.look ?? null,
      beat: data.beat ? { period: 60000 / data.beat.bpm, first: data.beat.first_ms } : null,
    };
    const toWords = (words) =>
      words?.length ? words.map(([ms, text, color]) => ({ ms, text, color: color ?? null })) : undefined;
    lines = data.lines.map(([ms, text, words, end, bg], i) => ({
      ms,
      text,
      words: toWords(words),
      end: end ?? 0,
      bg: toWords(bg),
      translation: data.translation?.[i] ?? null,
      romanized: data.romanized?.[i] ?? null,
      voice: data.voices?.[i] ?? 0,
    }));
    // With the effects, the intro and each break of at least GAP_MS get an empty line of their own, for
    // their dots (the view rests on it meanwhile).
    if (meta.look?.effects) {
      const out = [];
      lines.forEach((l, i) => {
        const from = i === 0 ? 0 : lineEnd(i - 1, lines);
        if (l.text && l.ms - from >= GAP_MS && (i === 0 || lines[i - 1].text))
          out.push({ ms: from, text: '', end: l.ms, voice: 0, translation: null });
        out.push(l);
      });
      lines = out;
    }
    ends = lines.map((_, i) => lineEnd(i));
    buildKeys();
    refresh();
  },
});
