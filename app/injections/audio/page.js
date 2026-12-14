// Audio: one Web Audio graph on the page's own <video>, shared by every audio plugin (audio.rs).
//
// - The graph is created on the first `play` of a <video>, once per element, in one AudioContext:
//   video → input → [effects] → trim → master → destination. A node that is neutral is left out
//   of the chain (it is kept, and reconnected when it is needed again).
// - createMediaElementSource cannot be undone: from then on the element only sounds through the
//   graph (and the site reuses the same element for every track). So the path to `destination` is
//   never cut: connections are changed by adding the new ones before removing the old ones, and
//   every bypass happens inside the graph.
// - While an ad plays every parameter goes back to neutral in 30 ms and nothing is scheduled,
//   measured or skipped. No player at all counts as an ad.
// - Failure guard: if the context will not run, or the graph passes only digital silence while the
//   video plays, the module marks the tab session (sessionStorage) and reloads the page once; with
//   the mark it creates no graph. Losing the effects is better than losing the sound.
// - Every curve and ramp is scheduled on the audio clock (AudioParam), never with JS timers, which
//   Chromium holds back while the window is hidden.
if (window.top !== window) return;

// Every selector and site-state read lives here (not verified from the repository; see DESIGN.md).
const SELECTORS = {
  player: '#movie_player',
  // Its getState() is the site's state: `player.adPlaying`, `queue`.
  playerBar: 'ytmusic-player-bar',
  // The rows of a playlist page and of the queue (the mix buttons go between them).
  listRows: 'ytmusic-playlist-shelf-renderer ytmusic-responsive-list-item-renderer',
  queueRows: 'ytmusic-player-queue ytmusic-player-queue-item',
  rowLink: 'a[href*="watch?v="]',
  // The expanded player page: the layout's attribute while it is open, and the artwork's box.
  layout: 'ytmusic-app-layout',
  playerOpenAttr: 'player-page-open',
  artwork: 'ytmusic-player-page #player',
};
const OFF_KEY = 'feathertune-audio-off';
const RAMP = 0.03;
// The context is suspended after this long paused, and resumed on `play`.
const SUSPEND_MS = 10000;
// Failure guard: digital silence for GUARD_ZERO_S after GUARD_FROM_S of a track trips it.
const GUARD_FROM_S = 5;
const GUARD_ZERO_S = 4;
// The guard only looks until it has heard sound once through the graph.
const GUARD_UNTIL_S = 60;

const off = (() => {
  try {
    return sessionStorage.getItem(OFF_KEY) === '1';
  } catch {
    return false;
  }
})();

let data = null;
let ctx = null;
let nodes = null;
// The connections in place, as [from, to] pairs.
let edges = [];
const sources = new WeakMap();
let video = null;
let ad = true;
let suspendTimer = 0;
let worklet = 'untested';
const guard = { done: false, zeroFrom: null, resumeAt: null };

// --- site state ---

const siteState = () => {
  try {
    return (feathertune.dom?.playerBar?.() ?? document.querySelector(SELECTORS.playerBar))?.getState?.() ?? null;
  } catch {
    return null;
  }
};
const adNow = () => {
  const player = feathertune.dom?.player?.() ?? document.querySelector(SELECTORS.player);
  if (!player) return true;
  if (player.classList.contains('ad-showing') || player.classList.contains('ad-interrupting')) return true;
  return siteState()?.player?.adPlaying === true;
};
const on = (plugin) => !!data?.plugins?.[plugin];
const anyOn = () => !!data && Object.values(data.plugins || {}).some(Boolean);

// --- parameters ---

// Moves a parameter to `value` in about 30 ms from where it is now, dropping what was scheduled.
const ramp = (param, value) => {
  const t = ctx.currentTime;
  param.cancelAndHoldAtTime(t);
  param.setTargetAtTime(value, t, RAMP / 3);
};
const dbToGain = (db) => Math.pow(10, db / 20);

// --- the graph ---

// The chain from `input` to `destination`: the effect nodes in use, in their fixed order.
const chain = () => [nodes.input, ...inChain, nodes.trim, nodes.master, ctx.destination];
// Effect nodes in the chain now, and the ones on their way out (ramping to neutral first).
let inChain = [];
const leaving = new Set();
let settleTimer = 0;
// Side branches (taps) that must be connected now: [from, to] pairs.
const taps = () => {
  const list = [];
  if (analyserUsers.size) list.push([nodes.input, nodes.analyser]);
  if (tapNode) list.push([nodes.input, tapNode], [tapNode, nodes.zero], [nodes.zero, ctx.destination]);
  if (echo.on) {
    list.push([nodes.trim, nodes.echoSend], [nodes.echoSend, nodes.delay], [nodes.delay, nodes.feedback]);
    list.push([nodes.feedback, nodes.delay], [nodes.delay, nodes.echoWet], [nodes.echoWet, ctx.destination]);
  }
  return list;
};

const wire = () => {
  if (!nodes) return;
  const list = chain();
  const want = [];
  // A sound effect is a unit (`in` … `out`, wired inside once); everything else is one node.
  for (let i = 0; i < list.length - 1; i++) {
    const a = list[i];
    const b = list[i + 1];
    want.push([a.unit ? a.out : a, b.unit ? b.in : b]);
  }
  want.push(...taps());
  const has = (set, [a, b]) => set.some(([x, y]) => x === a && y === b);
  // New connections first, so the sound always has a path.
  for (const e of want) if (!has(edges, e)) e[0].connect(e[1]);
  for (const e of edges) {
    if (has(want, e)) continue;
    try {
      e[0].disconnect(e[1]);
    } catch {}
  }
  edges = want;
};

// --- equalizer and compressor ---

// 10 bands, 31 Hz to 16 kHz: shelves at the ends, peaking filters between.
const EQ_FREQUENCIES = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
const EQ_Q = 1.4;
// The compressor presets. Neutral (out of the chain) is threshold 0 dB, ratio 1.
const COMPRESSORS = {
  // Gentle glue: only the loudest peaks are pulled down a little.
  soft: { threshold: -18, knee: 12, ratio: 2, attack: 0.01, release: 0.25, makeup: 2 },
  // Quiet listening: loud passages come down a lot, so quiet ones can be turned up.
  night: { threshold: -30, knee: 10, ratio: 5, attack: 0.003, release: 0.3, makeup: 6 },
  // Strong levelling, close to a limiter.
  strong: { threshold: -24, knee: 4, ratio: 10, attack: 0.001, release: 0.12, makeup: 5 },
};

const eqGains = () => (on('equalizer') && Array.isArray(data?.eq) ? data.eq : []);
const compressor = () => (on('compressor') ? COMPRESSORS[data?.compressor] : null);

// --- sound effects ---
//
// One or several, between the equalizer and the compressor (which keeps a louder effect in check), in
// this fixed order. Each is a unit: `in` → dry → `out` and `in` → the effect → wet → `out`, wired
// inside once, built the first time the effect is chosen and kept. Neutral is dry 1, wet 0: it comes
// and goes in 30 ms and leaves the chain like any node (and during an ad, like every effect).
const EFFECTS = ['karaoke', 'mono', 'wide', 'party', '8d', 'reverb'];
// 8D: the sound circles once every 8 s, almost from one side to the other.
const CIRCLE_HZ = 0.125;
const CIRCLE_DEPTH = 0.9;
// Reverb: a hall's tail (to -60 dB) mixed in under the dry sound.
const REVERB_S = 2.4;
const REVERB_WET = 0.35;
// Wide stereo: the side (L - R) times this, the middle as it is.
const WIDE = 1.6;
// Karaoke: the middle (L + R, where the voice is) cancelled, the lows kept.
const KARAOKE_LOW_HZ = 150;
// Party in the next room (a bathroom, a garage): the music through a wall. Mono, the highs gone
// (two low-passes, 24 dB per octave), the bass thumping a little more, in a small tiled room.
const PARTY_LOW_PASS_HZ = 420;
const PARTY_BASS_HZ = 110;
const PARTY_BASS_DB = 5;
const PARTY_ROOM_S = 0.7;
const PARTY_ROOM_WET = 0.45;
const units = {};
const effectUnits = () => {
  const kinds = Array.isArray(data?.effects) ? data.effects : [];
  if (!nodes || !on('sound_effects')) return [];
  return EFFECTS.filter((k) => kinds.includes(k)).map((k) => (units[k] ||= makeUnit(k)));
};
// A node that mixes what it gets down to one channel (or up to two: `channels` 2).
const channels = (node, n) => {
  node.channelCount = n;
  node.channelCountMode = 'explicit';
  node.channelInterpretation = 'speakers';
  return node;
};
// A room's impulse response: noise decaying to -60 dB over `seconds`, a different one per side.
const impulse = (seconds) => {
  const n = Math.round(seconds * ctx.sampleRate);
  const buffer = ctx.createBuffer(2, n, ctx.sampleRate);
  for (let c = 0; c < 2; c++) {
    const d = buffer.getChannelData(c);
    for (let i = 0; i < n; i++) d[i] = (Math.random() * 2 - 1) * Math.pow(10, (-3 * i) / n);
  }
  return buffer;
};
const makeUnit = (kind) => {
  const u = { unit: true, kind, in: ctx.createGain(), out: ctx.createGain(), dry: ctx.createGain(), wet: ctx.createGain() };
  u.dryTo = kind === 'reverb' ? 1 : 0;
  u.wetTo = kind === 'reverb' ? REVERB_WET : 1;
  u.dry.gain.value = 1;
  u.wet.gain.value = 0;
  u.in.connect(u.dry).connect(u.out);
  u.wet.connect(u.out);
  // The splitter takes channels as they are: a mono track goes to both sides first.
  const stereo = () => u.in.connect(channels(ctx.createGain(), 2));
  if (kind === '8d') {
    const pan = ctx.createStereoPanner();
    const lfo = ctx.createOscillator();
    const depth = ctx.createGain();
    lfo.frequency.value = CIRCLE_HZ;
    depth.gain.value = CIRCLE_DEPTH;
    lfo.connect(depth).connect(pan.pan);
    lfo.start();
    u.lfo = lfo;
    u.in.connect(pan).connect(u.wet);
  } else if (kind === 'reverb') {
    const convolver = ctx.createConvolver();
    convolver.buffer = impulse(REVERB_S);
    u.convolvers = [convolver];
    u.in.connect(convolver).connect(u.wet);
  } else if (kind === 'party') {
    let wall = u.in.connect(channels(ctx.createGain(), 1));
    for (let i = 0; i < 2; i++) {
      const low = ctx.createBiquadFilter();
      low.type = 'lowpass';
      low.frequency.value = PARTY_LOW_PASS_HZ;
      low.Q.value = 0.7;
      wall = wall.connect(low);
    }
    const bass = ctx.createBiquadFilter();
    bass.type = 'lowshelf';
    bass.frequency.value = PARTY_BASS_HZ;
    bass.gain.value = PARTY_BASS_DB;
    wall = wall.connect(bass);
    wall.connect(u.wet);
    const room = ctx.createConvolver();
    room.buffer = impulse(PARTY_ROOM_S);
    u.convolvers = [room];
    const roomWet = ctx.createGain();
    roomWet.gain.value = PARTY_ROOM_WET;
    wall.connect(room).connect(roomWet).connect(u.wet);
  } else if (kind === 'wide') {
    const split = ctx.createChannelSplitter(2);
    const merge = ctx.createChannelMerger(2);
    const same = (1 + WIDE) / 2;
    const cross = (1 - WIDE) / 2;
    for (const [from, to, g] of [[0, 0, same], [1, 0, cross], [0, 1, cross], [1, 1, same]]) {
      const n = ctx.createGain();
      n.gain.value = g;
      split.connect(n, from);
      n.connect(merge, 0, to);
    }
    stereo().connect(split);
    merge.connect(u.wet);
  } else if (kind === 'karaoke') {
    const split = ctx.createChannelSplitter(2);
    const side = channels(ctx.createGain(), 1);
    const minus = ctx.createGain();
    minus.gain.value = -1;
    stereo().connect(split);
    split.connect(side, 0);
    split.connect(minus, 1).connect(side);
    side.connect(u.wet);
    const low = ctx.createBiquadFilter();
    low.type = 'lowpass';
    low.frequency.value = KARAOKE_LOW_HZ;
    u.in.connect(low).connect(u.wet);
  } else {
    u.in.connect(channels(ctx.createGain(), 1)).connect(u.wet);
  }
  return u;
};

// The effect nodes the settings want now, in chain order (none during an ad).
const wanted = () => {
  if (ad) return [];
  const list = [];
  eqGains().forEach((g, i) => g && list.push(nodes.eq[i]));
  list.push(...effectUnits());
  if (compressor()) list.push(nodes.compressor);
  if (bassCut.on) list.push(nodes.bass);
  if (sweep.on) list.push(nodes.sweep);
  return list;
};
// The fixed order of every effect node.
const order = () => [
  ...nodes.eq,
  ...EFFECTS.map((k) => units[k]).filter(Boolean),
  nodes.compressor,
  nodes.bass,
  nodes.sweep,
];

const neutralize = (node) => {
  if (node.unit) {
    ramp(node.dry.gain, 1);
    ramp(node.wet.gain, 0);
  } else if (node === nodes.sweep) {
    ramp(node.frequency, SWEEP_FROM_HZ);
  } else if (node === nodes.compressor) {
    ramp(node.threshold, 0);
    ramp(node.ratio, 1);
  } else {
    ramp(node.gain, 0);
  }
};
const target = (node) => {
  // The sweep's frequency and the bass cut are scheduled by the transition (armSweep, startOverlap).
  if (node === nodes.sweep || node === nodes.bass) return;
  if (node.unit) {
    ramp(node.dry.gain, node.dryTo);
    ramp(node.wet.gain, node.wetTo);
  } else if (node === nodes.compressor) {
    const c = compressor();
    for (const k of ['threshold', 'knee', 'ratio', 'attack', 'release']) ramp(node[k], c[k]);
  } else {
    ramp(node.gain, eqGains()[nodes.eq.indexOf(node)]);
  }
};

// The trim's gain: the equalizer's pre-gain (minus its largest boost, so it never clips) plus the
// compressor's make-up.
const trimGain = () => {
  if (ad) return 1;
  const boost = Math.max(0, ...eqGains());
  return dbToGain(-boost + (compressor()?.makeup ?? 0));
};

// Every parameter to what the settings ask (or neutral during an ad), in 30 ms. A node that is no
// longer wanted ramps to neutral first and leaves the chain 100 ms later.
const apply = () => {
  if (!nodes) return;
  const want = new Set(wanted());
  for (const n of inChain) {
    if (!want.has(n)) {
      neutralize(n);
      leaving.add(n);
    }
  }
  for (const n of want) leaving.delete(n);
  inChain = order().filter((n) => want.has(n) || leaving.has(n));
  wire();
  for (const n of want) target(n);
  ramp(nodes.trim.gain, trimGain());
  if (ad) ramp(nodes.master.gain, 1);
  if (leaving.size) {
    clearTimeout(settleTimer);
    settleTimer = setTimeout(() => {
      inChain = inChain.filter((n) => !leaving.has(n));
      leaving.clear();
      wire();
      for (const [k, u] of Object.entries(units)) {
        if (inChain.includes(u)) continue;
        try {
          u.lfo?.stop();
          u.in.disconnect();
          u.out.disconnect();
          u.dry.disconnect();
          u.wet.disconnect();
          for (const c of u.convolvers ?? []) c.buffer = null;
        } catch {}
        delete units[k];
      }
    }, 100);
  }
};

// The analyser is connected only while something reads from it.
const analyserUsers = new Set();
const useAnalyser = (user, wanted) => {
  if (wanted === analyserUsers.has(user)) return;
  if (wanted) analyserUsers.add(user);
  else analyserUsers.delete(user);
  wire();
};
const level = (() => {
  let buffer = null;
  // The RMS of the last few ms at the input, in dBFS (-Infinity: digital silence).
  return () => {
    buffer ||= new Float32Array(nodes.analyser.fftSize);
    nodes.analyser.getFloatTimeDomainData(buffer);
    let sum = 0;
    for (const x of buffer) sum += x * x;
    return sum ? 10 * Math.log10(sum / buffer.length) + 3.01 : -Infinity;
  };
})();

const createGraph = (element) => {
  if (!ctx) {
    ctx = new AudioContext({ latencyHint: 'playback' });
    nodes = {
      input: ctx.createGain(),
      trim: ctx.createGain(),
      master: ctx.createGain(),
      analyser: ctx.createAnalyser(),
      eq: EQ_FREQUENCIES.map((f, i) => {
        const band = ctx.createBiquadFilter();
        band.type = i === 0 ? 'lowshelf' : i === EQ_FREQUENCIES.length - 1 ? 'highshelf' : 'peaking';
        band.frequency.value = f;
        band.Q.value = EQ_Q;
        band.gain.value = 0;
        return band;
      }),
      compressor: ctx.createDynamicsCompressor(),
      // A mix's filter effect: a high-pass rising on the outgoing track.
      sweep: ctx.createBiquadFilter(),
      // The bass swap of an overlapping transition: the outgoing track's lows go down halfway.
      bass: ctx.createBiquadFilter(),
      // The echo on a fading tail: trim → send → delay ⇄ feedback, delay → wet → destination.
      echoSend: ctx.createGain(),
      delay: ctx.createDelay(2),
      feedback: ctx.createGain(),
      echoWet: ctx.createGain(),
    };
    nodes.echoSend.gain.value = 0;
    nodes.feedback.gain.value = ECHO_FEEDBACK;
    nodes.echoWet.gain.value = ECHO_WET;
    nodes.analyser.fftSize = 2048;
    nodes.compressor.threshold.value = 0;
    nodes.compressor.ratio.value = 1;
    nodes.sweep.type = 'highpass';
    nodes.sweep.frequency.value = SWEEP_FROM_HZ;
    nodes.sweep.Q.value = 0.7;
    nodes.bass.type = 'lowshelf';
    nodes.bass.frequency.value = BASS_HZ;
    nodes.bass.gain.value = 0;
  }
  if (!sources.has(element)) {
    const source = ctx.createMediaElementSource(element);
    // Never disconnected: every element the site uses feeds the same input.
    source.connect(nodes.input);
    sources.set(element, source);
  }
  ensureWorklet();
  if (!element.paused && ctx.state === 'suspended') ctx.resume().catch(() => {});
  apply();
};

const ensureWorklet = () => {
  if (ctx && worklet === 'untested' && on('track_analysis')) testWorklet();
};

// Whether an AudioWorklet module from a Blob loads under the site's CSP (the probe reports it).
const testWorklet = () => {
  if (!ctx.audioWorklet) {
    worklet = 'missing';
    return;
  }
  // The module is the analysis tap itself (see track analysis).
  const url = URL.createObjectURL(new Blob([TAP_CODE], { type: 'application/javascript' }));
  ctx.audioWorklet
    .addModule(url)
    .then(() => (worklet = 'ok'))
    .catch(() => (worklet = 'blocked'))
    .finally(() => URL.revokeObjectURL(url));
};

const trip = (why) => {
  console.warn(`[feathertune] audio: ${why}; the graph is off until this tab is closed, reloading once`);
  try {
    sessionStorage.setItem(OFF_KEY, '1');
  } catch {
    return;
  }
  location.reload();
};

// The failure guard, on the video's own timeupdate (about 4 a second).
const checkGuard = (v) => {
  if (guard.done || !ctx) return;
  const playing = !v.paused && !v.muted && v.volume > 0 && v.readyState >= 3;
  if (!playing || ad) {
    guard.zeroFrom = null;
    useAnalyser('guard', false);
    return;
  }
  const nowS = performance.now() / 1000;
  if (ctx.state !== 'running') {
    if (guard.resumeAt === null) {
      guard.resumeAt = nowS;
      ctx.resume().catch(() => {});
    } else if (nowS - guard.resumeAt > 1.5) {
      trip('the audio context does not run');
    }
    return;
  }
  guard.resumeAt = null;
  const t = songTime(v);
  if (t < GUARD_FROM_S || t > GUARD_UNTIL_S) {
    useAnalyser('guard', false);
    guard.zeroFrom = null;
    return;
  }
  const connected = analyserUsers.has('guard');
  useAnalyser('guard', true);
  if (!connected) return;
  if (level() > -Infinity) {
    guard.done = true;
    useAnalyser('guard', false);
    return;
  }
  guard.zeroFrom ??= nowS;
  if (nowS - guard.zeroFrom >= GUARD_ZERO_S) trip('only silence passes through the graph');
};

// --- crossfade (one player) ---
//
// At the `out` point (the track's end minus the fade, by default) `master` goes down along the
// curve; when the fade is over the module seeks to `duration - 0.05` so the track ends by itself
// and the site picks the next one (repeat, shuffle and autoplay stay the site's). The next track
// fades in only after a fade-out (so a track started any other way never dips). The fade is armed
// from the video's own timeupdate (about 4 a second) and scheduled on the audio clock; it is
// rescheduled on pause, seek and rate changes. Nothing is scheduled during an ad. With the transition
// voice (deck.rs, below) the fade-out is the voice's instead, and this page moves on at its start.

const CURVE_POINTS = 256;
const ARM_BEFORE_S = 1;
const SKIP_FADE_IN_S = 0.3;
const ECHO_FEEDBACK = 0.45;
const ECHO_WET = 0.5;
const ECHO_DEFAULT_S = 0.375;
// How long the echo keeps ringing after the fade.
const ECHO_RING_S = 5;
// The filter effect: the high-pass rises from (neutral) to this over the fade.
const SWEEP_FROM_HZ = 20;
const SWEEP_TO_HZ = 1000;
// The bass swap (with the transition voice): the incoming track's low shelf at 200 Hz, -24 dB until
// the fade's half.
const BASS_HZ = 200;
const BASS_CUT_DB = -24;
// The tempo effect goes back to 1.0 over 8 bars once this page plays the track.
const RATE_BACK_BEATS = 32;
// A command from Rust older than this is dropped (the page reloaded meanwhile, say).
const COMMAND_TTL_MS = 5000;
// A preview starts this long before the transition.
const PREVIEW_LEAD_S = 3;

// Fade-out curves, from 1 to 0 (the fade-in is the same curve backwards).
const CURVES = (() => {
  const make = (f) => Float32Array.from({ length: CURVE_POINTS }, (_, i) => f(i / (CURVE_POINTS - 1)));
  return {
    linear: make((t) => 1 - t),
    equal_power: make((t) => Math.cos((t * Math.PI) / 2)),
    s_curve: make((t) => 0.5 * (1 + Math.cos(Math.PI * t))),
    exponential: make((t) => (Math.pow(10, -3 * t) - 0.001) / 0.999),
  };
})();
const FADE_IN = Object.fromEntries(Object.entries(CURVES).map(([k, c]) => [k, Float32Array.from(c).reverse()]));

// The curve's value at p (0..1) and the part of it from p to the end.
const valueAt = (curve, p) => curve[Math.min(curve.length - 1, Math.round(p * (curve.length - 1)))];
const slice = (curve, p) => {
  if (p <= 0) return curve;
  const n = Math.max(2, Math.round((1 - p) * (curve.length - 1)) + 1);
  return Float32Array.from({ length: n }, (_, i) => valueAt(curve, p + ((1 - p) * i) / (n - 1)));
};

let trackId = null;
// The analysis of the current and next track (from Rust; see track_analysis).
const factsFor = (id) => (id ? [data?.facts?.current, data?.facts?.next].find((f) => f?.id === id) ?? null : null);
const facts = () => factsFor(trackId);
// The fade of the current track: { out, dur, curve, curveName, echo, filter, bass_swap, tempo, mode, to,
// in } in video seconds, or null.
let fade = null;
let armed = false;
let held = false;
// The fade-out reached its end (or was cut short by a track change).
let faded = false;
// Where our own seek goes (null: none). A seek elsewhere is the user's, even while ours is pending.
let ownSeek = null;
const echo = { on: false, until: 0 };
const sweep = { on: false };
const bassCut = { on: false };
// An overlapping transition through the transition voice (deck.rs), from its `overlap` command until
// about a second after the fade's end: { from, to, at_ms, swap_ms, dur_ms, curve, rate, bass_swap,
// beat_ms, swapped, clock }.
let overlap = null;
// The tempo effect on the incoming track: { from, start, len } in video seconds.
let rateBack = null;
// A mix's transition being previewed from the Mix tab (a pair, while its `from` track plays).
let preview = null;
// After a mix's fade: where its incoming track starts, { from, id, at }.
let pendingIn = null;
let lastSeq = 0;

const currentId = () => {
  const player = document.querySelector(SELECTORS.player);
  return player?.getVideoData?.()?.video_id || new URLSearchParams(location.search).get('v');
};
const repeatOne = (v) => v.loop || siteState()?.queue?.repeatMode === 'ONE';
// The track's time and length (s), which every time in this module is: in a gapless queue the
// <video>'s go on counting from the first track (core/page.js, `feathertune.clock`).
const songTime = (v) => feathertune.clock.time(v);
const songLength = (v) => feathertune.clock.duration(v);
// `silence`: the time skipped is known to be silent (skip_silence); otherwise the analysis of the
// track ends there, sent only if it was heard to the end (a partial one would be kept for good).
const seekTo = (v, t, silence = false) => {
  if (Math.abs(songTime(v) - t) < 0.01) return;
  if (silence) skipAnalysis(t);
  else if (analysis) stopAnalysis(analysis.id === trackId && t >= analysis.duration - 0.5);
  ownSeek = t;
  feathertune.clock.seek(v, t);
};

// The mix's transition out of this track (mixes.rs `plan`: a pair, a playlist's defaults or auto),
// or the one being previewed.
const transition = () => {
  if (preview?.from === trackId) return preview;
  const t = data?.transition;
  return t && t.from === trackId ? t : null;
};

// The fade for this track: the mix's transition, else the global settings.
const planFade = (v) => {
  const c = data?.crossfade;
  const m = transition();
  const ms = m ? m.duration_ms : c?.duration_ms;
  const length = songLength(v);
  if (!on('crossfade') || !ms || ad || repeatOne(v) || !Number.isFinite(length)) return null;
  const dur = ms / 1000;
  // Before the final silence, once it is known.
  const tail = facts()?.tail_ms;
  let end = tail && tail / 1000 < length ? tail / 1000 : length;
  // A track that fades out by itself: halfway into its own fade (a fade over a fade is not heard).
  const own = facts()?.fade_ms;
  if (own) end = Math.min(end, own / 1000 + dur / 2);
  let out = end - dur;
  if (m && Number.isFinite(m.out_ms)) {
    if (m.mode !== 'pair' && end < 3 * dur) return null;
    out = Math.min(m.out_ms / 1000, length - dur);
  } else if (end < 3 * dur) {
    return null;
  }
  if (out < 0) return null;
  const name = m ? m.curve : c.curve;
  const curveName = CURVES[name] ? name : 'equal_power';
  return {
    length,
    out,
    dur,
    curve: CURVES[curveName],
    curveName,
    echo: m ? !!m.effects?.echo : !!c.echo,
    filter: !!m?.effects?.filter,
    bass_swap: !!m?.effects?.bass_swap,
    tempo: !!m?.effects?.tempo,
    mode: m?.mode ?? 'global',
    to: m?.to ?? null,
    in: m ? (m.in_ms || 0) / 1000 : 0,
  };
};

// Schedules the fade-out (or what is left of it) from the video's time now.
const arm = (v) => {
  if (!fade || ad) return;
  const g = nodes.master.gain;
  const now = ctx.currentTime;
  const rate = v.playbackRate || 1;
  const t = songTime(v);
  const begin = Math.max(now + RAMP, now + (fade.out - t) / rate);
  const p = Math.min(1, Math.max(0, (t + (begin - now) * rate - fade.out) / fade.dur));
  g.cancelAndHoldAtTime(now);
  g.setValueAtTime(g.value, now);
  g.linearRampToValueAtTime(valueAt(fade.curve, p), begin);
  const length = ((1 - p) * fade.dur) / rate;
  try {
    if (length > 0.02) g.setValueCurveAtTime(slice(fade.curve, p), begin + 0.001, length);
    else g.linearRampToValueAtTime(0, begin + Math.max(0.001, length));
  } catch {
    g.linearRampToValueAtTime(0, begin + Math.max(0.001, length));
  }
  held = false;
  armed = true;
  if (fade.echo) armEcho(v, begin, p, length);
  if (fade.filter) armSweep(begin, p, length);
};

// The filter: the high-pass enters the chain and rises along the fade (exponentially, as heard).
const armSweep = (begin, p, length) => {
  if (!sweep.on) {
    sweep.on = true;
    apply();
  }
  const f = nodes.sweep.frequency;
  const now = ctx.currentTime;
  f.cancelAndHoldAtTime(now);
  f.setValueAtTime(Math.max(SWEEP_FROM_HZ, f.value), now);
  f.exponentialRampToValueAtTime(SWEEP_FROM_HZ * Math.pow(SWEEP_TO_HZ / SWEEP_FROM_HZ, p), begin);
  f.exponentialRampToValueAtTime(SWEEP_TO_HZ, begin + Math.max(0.02, length));
};
// The high-pass back to neutral and out of the chain.
const stopSweep = () => {
  if (!sweep.on) return;
  sweep.on = false;
  apply();
};

// The echo: the send opens for the middle of the fade, so its repeats ring on after the track.
const armEcho = (v, begin, p, length) => {
  const beat = facts()?.bpm ? 60 / facts().bpm : ECHO_DEFAULT_S;
  nodes.delay.delayTime.setValueAtTime(Math.min(1.5, beat), ctx.currentTime);
  const send = nodes.echoSend.gain;
  send.cancelAndHoldAtTime(ctx.currentTime);
  const at = (q) => begin + Math.max(0, ((q - p) / (1 - p || 1)) * length);
  send.setValueAtTime(p < 0.5 ? 0 : send.value, ctx.currentTime);
  if (p < 0.85) {
    send.setTargetAtTime(1, at(0.5), RAMP / 3);
    send.setTargetAtTime(0, at(0.85), RAMP / 3);
  }
  ramp(nodes.echoWet.gain, ECHO_WET);
  echo.on = true;
  echo.until = begin + length + ECHO_RING_S;
  wire();
};
const stopEcho = (now) => {
  if (!echo.on) return;
  ramp(nodes.echoSend.gain, 0);
  if (now) {
    ramp(nodes.echoWet.gain, 0);
    echo.until = ctx.currentTime + 0.1;
  }
};

// Pause, seek, rate change or ad: hold the fade where it is; it is armed again from timeupdate. An
// overlap not swapped yet is dropped (Rust then stops the voice).
const holdFade = () => {
  if (overlap && !overlap.swapped) overlapOff();
  if (!armed) return;
  nodes.master.gain.cancelAndHoldAtTime(ctx.currentTime);
  nodes.echoSend.gain.cancelAndHoldAtTime(ctx.currentTime);
  nodes.sweep.frequency.cancelAndHoldAtTime(ctx.currentTime);
  armed = false;
  held = true;
};
// Back to full level in 30 ms, nothing scheduled.
const cancelFade = () => {
  held = false;
  armed = false;
  ramp(nodes.master.gain, 1);
  stopEcho(false);
  stopSweep();
};

const inWindow = (t) => fade && t >= fade.out - ARM_BEFORE_S && t < fade.out + fade.dur;

// The next track starts: it fades in if the last one faded out (a short fade if it was cut off).
const startTrack = (v, id) => {
  if (analysis && analysis.id !== id) stopAnalysis(analysis.t >= analysis.duration - 1.5);
  const cut = (armed || held) && !faded;
  const prev = nodes.master.gain.value;
  // A mix's incoming track: where it starts (see enterAt).
  if (pendingIn && pendingIn.id !== id) pendingIn = null;
  trackId = id;
  held = false;
  armed = false;
  faded = false;
  preview = null;
  ownSeek = null;
  guard.zeroFrom = null;
  guard.resumeAt = null;
  stopSweep();
  stopBassCut();
  if (rateBack) {
    rateBack = null;
    v.playbackRate = 1;
  }
  resetQuiet();
  fade = planFade(v);
  if (overlap && !ad) {
    // The voice plays the end of the last track: this one fades in along the curve, from where the fade is.
    if (overlap.swapped && id !== overlap.from) return overlapIn(v, id);
    // Another track before the swap: back to one player.
    if (!overlap.swapped) overlapOff();
  }
  if (!on('crossfade')) {
    overlapOff();
    if (!ad && prev < 0.99) ramp(nodes.master.gain, 1);
    return;
  }
  if (ad || prev > 0.98) return;
  const curveName = data?.crossfade?.curve;
  const dur = cut ? SKIP_FADE_IN_S : (data?.crossfade?.fade_in_ms ?? 0) / 1000;
  const g = nodes.master.gain;
  const now = ctx.currentTime;
  g.cancelAndHoldAtTime(now);
  g.setValueAtTime(g.value, now);
  if (dur < 0.05) {
    g.setTargetAtTime(1, now, RAMP / 3);
    return;
  }
  // From where it is now to 1, along the fade-in curve.
  const curve = FADE_IN[curveName] || FADE_IN.equal_power;
  const scaled = Float32Array.from(curve, (x) => prev + (1 - prev) * x);
  try {
    g.setValueCurveAtTime(scaled, now + 0.001, dur);
  } catch {
    g.linearRampToValueAtTime(1, now + dur);
  }
};

const onTime = (v) => {
  if (echo.on && ctx.currentTime > echo.until) {
    echo.on = false;
    wire();
  }
  if (ad || v.paused) return;
  // Fast exit when no time-driven audio feature is active (plain EQ/compressor/effects/visualizer).
  if (
    !on('crossfade') &&
    !on('track_analysis') &&
    !on('skip_silence') &&
    !fade &&
    !overlap &&
    !rateBack &&
    !pendingIn &&
    !analysis
  ) {
    return;
  }
  const id = currentId();
  if (id && id !== trackId) startTrack(v, id);
  if (pendingIn && id) enterAt(v, id);
  if (overlap) overlapStep();
  if (rateBack) rateStep(v);
  if (!fade && on('crossfade')) fade = planFade(v);
  const t = songTime(v);
  if (analysis && !waiting) reanchor(v, 'tick');
  if (id) startAnalysis(v, id);
  skipSilence(v, t);
  // Repeat of the same track after its fade (a one-track queue on repeat-all): back in.
  if (faded && t < 2) startTrack(v, id);
  if (held && (!fade || !inWindow(t))) cancelFade();
  if (!fade || overlap) return;
  // The length can change late, also once the fade is armed (the player's 154 s becomes the track's
  // 153.6 s): planned again, and re-armed from where it is, so the fade ends with the track and its
  // tail never lands on the start of the next one (which then jumped up from the fade's level).
  if (!faded && Math.abs(songLength(v) - fade.length) > 0.05) {
    fade = planFade(v);
    if (armed) {
      if (fade) arm(v);
      else cancelFade();
    }
    if (!fade) return;
  }
  if (!armed && inWindow(t)) arm(v);
  // The fade is over: let the track end by itself (unless the fade already ends with it).
  if (armed && !faded && t >= fade.out + fade.dur - 0.05) {
    faded = true;
    if (fade.to && fade.in > 0) pendingIn = { from: trackId, id: fade.to, at: fade.in };
    const length = songLength(v);
    if (fade.out + fade.dur < length - 0.1) seekTo(v, length - 0.05);
  }
};

// A mix's incoming track starts at its in point, once its duration is known (before the analysis
// would start: a track entered late is not measured).
const enterAt = (v, id) => {
  if (id === pendingIn.from) return;
  if (id !== pendingIn.id) return void (pendingIn = null);
  const length = songLength(v);
  if (!Number.isFinite(length)) return;
  const at = pendingIn.at;
  pendingIn = null;
  if (at < length - 5 && songTime(v) < at) seekTo(v, at);
};

// Commands from Rust (mixes.rs): each runs once, and only while fresh.
const runCommand = (c) => {
  if (!c || !(c.seq > lastSeq)) return;
  lastSeq = c.seq;
  if (!(Date.now() - c.issued_ms < COMMAND_TTL_MS)) return;
  if (c.preview) previewMix(c.preview);
  if (c.overlap) startOverlap(c.overlap);
  if (c.overlap_off) overlapOff();
};

// --- the transition voice (deck.rs) ---
//
// Rust plays the END of this track in a hidden second webview (the voice), kept in step with this page,
// and this page moves on to the next track at the START of the fade: no seek in the middle of a track,
// no need to know which track comes next, and the title, lyrics, scrobbles and analysis change with
// the sound. This page only: on `overlap` (about 1.5 s before `out`) it drops whatever the one-player
// fade scheduled and, at `at_ms` (when it reaches `out`), goes down in `swap_ms` while the voice comes
// up (the same audio, so linear holds the level); then it seeks to the end so the site moves on
// (`advance`, on the audio clock), and the next track fades in along the curve from where the voice's
// fade-out is (`overlapIn`; with the bass swap its lows held down until halfway, with the tempo effect
// at the outgoing track's tempo, back to 1.0 over 8 bars). Anything wrong before the swap (a pause, a
// seek, a rate change, another track, `overlap_off`) goes back to the one-player fade; after it the
// next track keeps fading in. `deck()` tells Rust what this page plans and has in force.

const wall = () => performance.timeOrigin + performance.now();
// A wall-clock time on the audio clock.
const ctxAt = (wallMs) => {
  const ts = ctx.getOutputTimestamp?.();
  if (ts && ts.performanceTime > 0) return ts.contextTime + (wallMs - performance.timeOrigin - ts.performanceTime) / 1000;
  return ctx.currentTime + (wallMs - wall()) / 1000;
};
const finite = (x, lo, hi, fallback) => (Number.isFinite(x) ? Math.min(hi, Math.max(lo, x)) : fallback);

// `overlap` { from, at_ms, swap_ms, dur_ms, rate, bass_swap, beat_ms }: the swap at `at_ms` (this page's
// clock), when this track reaches `out`.
const startOverlap = (o) => {
  const v = video;
  if (!nodes || ad || !fade || !v || v.paused || o?.from !== trackId || !Number.isFinite(o.at_ms)) return;
  overlapOff();
  const swap = finite(o.swap_ms, 0, 1000, 60);
  const rate = finite(o.rate, 0.9, 1.1, 1);
  overlap = {
    from: trackId,
    to: fade.to,
    at_ms: o.at_ms,
    swap_ms: swap,
    dur_ms: finite(o.dur_ms, 50, 60000, fade.dur * 1000),
    curve: fade.curveName,
    rate: rate === 1.1 || rate === 0.9 ? 1 : rate,
    bass_swap: !!o.bass_swap,
    beat_ms: finite(o.beat_ms, 50, 2000, 500),
    swapped: false,
    clock: null,
  };
  pendingIn = null;
  const now = ctx.currentTime;
  // Nothing of the one-player fade stays (it arms 1 s before `out`, so it may have been scheduled).
  const g = nodes.master.gain;
  g.cancelAndHoldAtTime(now);
  g.setValueAtTime(g.value, now);
  nodes.echoSend.gain.cancelAndHoldAtTime(now);
  nodes.sweep.frequency.cancelAndHoldAtTime(now);
  stopEcho(false);
  stopSweep();
  const at = Math.max(now + RAMP, ctxAt(o.at_ms));
  g.linearRampToValueAtTime(1, at);
  g.linearRampToValueAtTime(0, at + swap / 1000);
  held = false;
  armed = true;
  // The advance on the audio clock (this window may be hidden, which holds timers back); timeupdate
  // is the fallback (onTime).
  const clock = ctx.createConstantSource();
  const silent = ctx.createGain();
  silent.gain.value = 0;
  clock.connect(silent).connect(ctx.destination);
  clock.onended = () => {
    silent.disconnect();
    if (overlap === o) advance();
  };
  clock.start();
  clock.stop(at + swap / 1000 + 0.02);
  overlap.clock = clock;
};
// The swap is over: this track ends now, so the site moves on (repeat, shuffle and autoplay stay its).
const advance = () => {
  const o = overlap;
  const v = video;
  if (!o || o.swapped || !v || ad || currentId() !== o.from) return;
  o.swapped = true;
  faded = true;
  if (fade?.to && fade.in > 0) pendingIn = { from: trackId, id: fade.to, at: fade.in };
  const length = songLength(v);
  if (Number.isFinite(length)) seekTo(v, length - 0.05);
};
// The next track: in along the fade-in curve from where the voice's fade-out is.
const overlapIn = (v, id) => {
  const o = overlap;
  const g = nodes.master.gain;
  const now = ctx.currentTime;
  const start = ctxAt(o.at_ms + o.swap_ms);
  const dur = o.dur_ms / 1000;
  const begin = Math.max(now + RAMP, start);
  const p = Math.min(1, Math.max(0, (begin - start) / dur));
  const curve = FADE_IN[o.curve] || FADE_IN.equal_power;
  g.cancelAndHoldAtTime(now);
  g.setValueAtTime(g.value, now);
  if (p >= 1 || (1 - p) * dur < 0.05) {
    g.setTargetAtTime(1, now, RAMP / 3);
  } else {
    g.linearRampToValueAtTime(valueAt(curve, p), begin);
    try {
      g.setValueCurveAtTime(slice(curve, p), begin + 0.001, (1 - p) * dur);
    } catch {
      g.linearRampToValueAtTime(1, begin + (1 - p) * dur);
    }
  }
  // The bass swap: this track's lows held down until the fade's half, then up over one beat.
  const half = start + dur / 2;
  if (o.bass_swap && half > now) {
    const b = nodes.bass.gain;
    b.cancelAndHoldAtTime(now);
    b.setValueAtTime(BASS_CUT_DB, now);
    b.setValueAtTime(BASS_CUT_DB, half);
    b.linearRampToValueAtTime(0, half + o.beat_ms / 1000);
    bassCut.on = true;
    apply();
  }
  // The tempo effect: at the outgoing track's tempo (measured for the track Rust expected), then back.
  if (o.rate !== 1 && id === o.to) {
    v.preservesPitch = true;
    v.playbackRate = o.rate;
    const bpm = facts()?.bpm;
    rateBack = { from: o.rate, start: songTime(v), len: bpm ? (RATE_BACK_BEATS * 60) / bpm : 16 };
  }
};
// On every timeupdate while an overlap is on: the advance if the audio clock did not run it, and the
// end of the overlap about a second after the fade's.
const overlapStep = () => {
  const o = overlap;
  if (!o.swapped && wall() >= o.at_ms + o.swap_ms + 20) advance();
  if (o.swapped && wall() > o.at_ms + o.swap_ms + o.dur_ms + 1000) {
    overlap = null;
    stopBassCut();
  }
};
const stopBassCut = () => {
  if (!bassCut.on) return;
  bassCut.on = false;
  apply();
};
// The voice failed or was cut (Rust's `overlap_off`, or this page). Before the swap: back to full level
// in 30 ms and nothing scheduled, so the one-player fade arms by itself if it is still time. After it:
// only forgotten (the next track keeps fading in).
const overlapOff = () => {
  const o = overlap;
  if (!o) return;
  overlap = null;
  try {
    o.clock?.stop();
  } catch {}
  if (o.swapped || !nodes || ad) return;
  ramp(nodes.master.gain, 1);
  held = false;
  armed = false;
};
// The tempo effect back to 1.0, in steps on timeupdate (a rate is not an AudioParam).
const rateStep = (v) => {
  const p = Math.min(1, (songTime(v) - rateBack.start) / rateBack.len);
  const rate = p >= 1 ? 1 : rateBack.from + (1 - rateBack.from) * p;
  if (Math.abs(v.playbackRate - rate) > 0.002 || rate === 1) v.playbackRate = rate;
  if (rate === 1) rateBack = null;
};
// The Mix tab's preview: the pair's transition, from a few seconds before it (only on its `from` track).
const previewMix = (pair) => {
  const v = video;
  if (!v || !nodes || ad || v.paused || pair.from !== trackId) return;
  if (armed) cancelFade();
  faded = false;
  preview = pair;
  fade = planFade(v);
  if (fade) seekTo(v, Math.max(0, fade.out - PREVIEW_LEAD_S));
};

const onSeek = (v, type) => {
  if (ownSeek !== null && Math.abs(songTime(v) - ownSeek) < 1) {
    if (type === 'seeked') {
      ownSeek = null;
      if (analysis?.offset === null) reanchor(v, 'resume');
    }
    return;
  }
  ownSeek = null;
  if (type !== 'seeking') return;
  // A seek by the user: this track is not measured in this session.
  stopAnalysis(false);
  quiet.userSeek = true;
  holdFade();
  if (!inWindow(songTime(v))) {
    cancelFade();
    faded = false;
  }
};

// --- track analysis ---
//
// The first time a track plays from its start (normal play: no ad, rate 1, no seek by the user),
// a tap on the input reads the samples and works out, on this page only:
// - an envelope: the level of three bands (< 250 Hz, mid, > 4 kHz) every 100 ms, as bytes;
// - where the sound starts and ends (above -50 dBFS);
// - the tempo and first beat: onset strength (spectral flux) over the first 60 s of sound,
//   autocorrelated between 60 and 200 BPM (which picks the octave), then refined within ±2% and
//   its phase over the whole track by a comb;
// - the key: a chromagram over the same 60 s against the Krumhansl profiles (an estimate).
// Only these numbers leave the page (audio_facts); the samples are never kept. The tap is an
// AudioWorklet when the site's CSP lets a Blob module load, else a ScriptProcessor; it outputs
// silence into a zero gain, and exists only while a track is being measured.
//
// Time: each block carries the audio clock's time of its first sample (the worklet's `currentFrame`,
// the ScriptProcessor's `playbackTime`), and an anchor (the song's time minus the audio clock's,
// read on each timeupdate) maps it to the song's time. A lost block is a hole at the right time
// instead of shrinking the timeline; small drifts move the anchor, and only a real jump (a stall
// over 1 s) ends the beat window. Files from an older algorithm (no `v`) or without a tempo are
// measured again the next time the track plays from its start.

const A = {
  FRAME: 1024,
  HOP: 512,
  CHROMA: 8192,
  CHROMA_EVERY_S: 0.5,
  BEAT_S: 60,
  BIN_S: 0.1,
  MAX_BINS: 9000,
  SILENCE_DB: -50,
  MIN_BEAT_S: 20,
  // The facts' version this algorithm writes (audio_facts.rs `VERSION`).
  VERSION: 2,
  // A gap between the anchor and the song's time over this is a jump, not a drift.
  JUMP_S: 1,
  // Under this the anchor follows smoothly; over it, at once.
  DRIFT_S: 0.05,
  // The tempo's refinement over the whole track: ±2%, coarse then fine steps.
  REFINE: 0.02,
};
const KEY_NAMES = ['C', 'C#', 'D', 'Eb', 'E', 'F', 'F#', 'G', 'Ab', 'A', 'Bb', 'B'];
const MAJOR = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const MINOR = [6.33, 2.68, 3.52, 5.38, 2.6, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
const TAP_CODE = `registerProcessor('feathertune-tap', class extends AudioWorkletProcessor {
  constructor() {
    super();
    this.pool = [new Float32Array(4096)];
    this.buf = new Float32Array(4096);
    this.n = 0;
    this.at = 0;
    this.next = -1;
    this.stopped = false;
    this.port.onmessage = (e) => {
      if (e.data === 0) {
        this.stopped = true;
      } else if (e.data instanceof Float32Array && e.data.length === 4096 && this.pool.length < 4) {
        this.pool.push(e.data);
      }
    };
  }
  process(inputs) {
    if (this.stopped) return false;
    const ch = inputs[0];
    if (!ch || !ch.length) return true;
    const a = ch[0], b = ch[1] || ch[0];
    if (this.n && currentFrame !== this.next) this.n = 0;
    for (let i = 0; i < a.length; i++) {
      if (this.n === 0) this.at = (currentFrame + i) / sampleRate;
      this.buf[this.n++] = (a[i] + b[i]) / 2;
      if (this.n === this.buf.length) {
        const out = this.buf;
        this.buf = this.pool.pop() || new Float32Array(4096);
        this.n = 0;
        this.port.postMessage({ b: out, t: this.at }, [out.buffer]);
      }
    }
    this.next = currentFrame + a.length;
    return true;
  }
});`;

// In-place radix-2 FFT (re, im of length n, a power of two), with tables and scratch buffers kept per size.
const fftTables = new Map();
const fftTable = (n) => {
  let t = fftTables.get(n);
  if (!t) {
    const rev = new Uint32Array(n);
    for (let i = 0, j = 0; i < n; i++) {
      rev[i] = j;
      let bit = n >> 1;
      for (; j & bit; bit >>= 1) j ^= bit;
      j |= bit;
    }
    const cos = new Float32Array(n / 2);
    const sin = new Float32Array(n / 2);
    for (let i = 0; i < n / 2; i++) {
      cos[i] = Math.cos((2 * Math.PI * i) / n);
      sin[i] = -Math.sin((2 * Math.PI * i) / n);
    }
    const win = Float32Array.from({ length: n }, (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / n));
    t = {
      rev,
      cos,
      sin,
      win,
      re: new Float32Array(n),
      im: new Float32Array(n),
      mag: new Float32Array(n / 2),
    };
    fftTables.set(n, t);
  }
  return t;
};
const fft = (re, im) => {
  const n = re.length;
  const t = fftTable(n);
  for (let i = 0; i < n; i++) {
    const j = t.rev[i];
    if (j > i) {
      const tr = re[i];
      re[i] = re[j];
      re[j] = tr;
      const ti = im[i];
      im[i] = im[j];
      im[j] = ti;
    }
  }
  for (let size = 2; size <= n; size <<= 1) {
    const half = size >> 1;
    const step = n / size;
    for (let start = 0; start < n; start += size) {
      for (let k = 0; k < half; k++) {
        const wr = t.cos[k * step];
        const wi = t.sin[k * step];
        const a = start + k;
        const b = a + half;
        const xr = re[b] * wr - im[b] * wi;
        const xi = re[b] * wi + im[b] * wr;
        re[b] = re[a] - xr;
        im[b] = im[a] - xi;
        re[a] += xr;
        im[a] += xi;
      }
    }
  }
  return t;
};
// The windowed spectrum's magnitudes of the last n samples of `ring` (a circular buffer at `pos`).
// Reuses the per-size scratch buffer (zero per-frame allocations); callers consume it immediately.
const spectrum = (ring, pos, n) => {
  const t = fftTable(n);
  const { re, im, win, mag } = t;
  const len = ring.length;
  for (let i = 0; i < n; i++) re[i] = ring[(pos - n + i + len) % len] * win[i];
  im.fill(0);
  fft(re, im);
  for (let k = 0; k < n / 2; k++) mag[k] = Math.hypot(re[k], im[k]);
  return mag;
};

let tapNode = null;
let tapKind = null;
let analysis = null;
// Tracks measured or given up in this page session.
const analysed = new Set();
// The element waits for data (a `waiting` event, until `playing`).
let waiting = false;
// The facts are this algorithm's and have a tempo (else the track is measured again).
const complete = (f) => !!f && f.v >= A.VERSION && !!f.bpm;

const ensureTap = () => {
  if (tapNode) return;
  nodes.zero ||= ctx.createGain();
  nodes.zero.gain.value = 0;
  if (worklet === 'ok') {
    const node = new AudioWorkletNode(ctx, 'feathertune-tap', { numberOfOutputs: 1, outputChannelCount: [1] });
    node.port.onmessage = (e) => {
      const buf = e.data.b;
      feed(buf, e.data.t);
      // Recycle the buffer back to the audio worklet so process() allocates nothing on the real-time thread.
      if (tapNode === node && buf instanceof Float32Array) {
        try {
          node.port.postMessage(buf, [buf.buffer]);
        } catch {}
      }
    };
    tapNode = node;
    tapKind = 'worklet';
  } else {
    let mono = null;
    tapNode = ctx.createScriptProcessor(4096, 2, 1);
    tapNode.onaudioprocess = (e) => {
      const input = e.inputBuffer;
      const a = input.getChannelData(0);
      const b = input.numberOfChannels > 1 ? input.getChannelData(1) : a;
      if (!mono || mono.length !== a.length) mono = new Float32Array(a.length);
      for (let i = 0; i < a.length; i++) mono[i] = (a[i] + b[i]) / 2;
      // `playbackTime` is when this block's output plays: one block after its input ended.
      feed(mono, e.playbackTime - (2 * a.length) / input.sampleRate);
    };
    tapKind = 'script';
  }
};
const dropTap = () => {
  if (!tapNode) return;
  const node = tapNode;
  tapNode = null;
  wire();
  if (node.port) {
    node.port.onmessage = null;
    try {
      node.port.postMessage(0);
      node.port.close();
    } catch {}
  } else {
    node.onaudioprocess = null;
  }
};

const startAnalysis = (v, id) => {
  if (!on('track_analysis') || analysed.has(id) || analysis || ad || v.playbackRate !== 1) return;
  const length = songLength(v);
  const f = facts();
  if ((f?.id === id && complete(f)) || songTime(v) > 0.5 || !Number.isFinite(length)) return;
  const sr = ctx.sampleRate;
  const fps = sr / A.HOP;
  analysis = {
    id,
    sr,
    fps,
    duration: length,
    t: songTime(v),
    // The song's time minus the audio clock's (null: read again on the next `playing` or timeupdate).
    offset: songTime(v) - ctx.currentTime,
    // The audio clock's time the next block starts at.
    next: null,
    ring: new Float32Array(A.CHROMA),
    pos: 0,
    sinceHop: 0,
    sinceChroma: 0,
    prev: null,
    lmA: new Float32Array(A.FRAME / 2),
    lmB: new Float32Array(A.FRAME / 2),
    lmNext: 0,
    // Per 100 ms bin: summed power of low, mid, high and the frame count.
    bins: new Float32Array(Math.min(A.MAX_BINS, Math.ceil(length / A.BIN_S) + 1) * 4),
    covered: 0,
    soundAt: null,
    leadLost: false,
    // The onset strength of the whole track, one per hop at its time (a lost block leaves zeros).
    onsets: new Float32Array(Math.ceil(Math.min(length, A.MAX_BINS * A.BIN_S) * fps) + 1),
    onsetsTo: 0,
    onsetFrom: null,
    beatOk: true,
    chroma: new Float32Array(12),
    chromaFrames: 0,
    // For the diagnostics (audio_facts `probe`): numbers only.
    probe: {
      tap: 'script',
      dropped_paused: 0,
      dropped_waiting: 0,
      dropped_ad: 0,
      gaps: 0,
      resyncs: 0,
      max_drift_ms: 0,
      beat_lost_s: null,
    },
  };
  ensureTap();
  analysis.probe.tap = tapKind;
  wire();
};

const stopAnalysis = (send) => {
  if (!analysis) return;
  const a = analysis;
  analysis = null;
  analysed.add(a.id);
  dropTap();
  if (send) {
    // Defer the autocorrelation + comb search off the track-switch tick so playback transition stays glitch-free.
    setTimeout(() => {
      const facts = finish(a);
      a.probe.max_drift_ms = Math.round(a.probe.max_drift_ms);
      const probe = JSON.stringify(a.probe);
      if (facts) window.__TAURI_INTERNALS__?.invoke('audio_facts', { facts: JSON.stringify(facts), probe }).catch(() => {});
    }, 0);
  }
};

// The anchor read again: on a timeupdate (`tick`), on `playing` after a pause (`resume`: the audio
// clock went on meanwhile) or after waiting for data (`stall`). On a tick it follows the drift
// smoothly; a stall moves it at once; over JUMP_S it is a jump, which ends the beat window.
const reanchor = (v, mode) => {
  const a = analysis;
  if (!a || !ctx) return;
  const now = songTime(v) - ctx.currentTime;
  if (a.offset === null || mode === 'resume') {
    a.offset = now;
    return;
  }
  const d = now - a.offset;
  const p = a.probe;
  if (mode === 'tick') p.max_drift_ms = Math.max(p.max_drift_ms, Math.abs(d) * 1000);
  if (Math.abs(d) > A.JUMP_S) {
    p.resyncs++;
    if (inBeatWindow(a) && a.beatOk) {
      a.beatOk = false;
      p.beat_lost_s = Math.round(songTime(v) * 10) / 10;
    }
    // Before any sound was heard: where it starts is not known (the time skipped was not heard).
    if (a.soundAt === null) a.leadLost = true;
    a.offset = now;
  } else if (mode === 'stall') {
    if (Math.abs(d) > A.DRIFT_S) p.resyncs++;
    a.offset = now;
  } else {
    a.offset += d / 4;
  }
};

// The samples of one block (mono) and the audio clock's time of its first one. Dropped while paused,
// waiting for data or during an ad; a lost block leaves a hole at its time.
const feed = (samples, at) => {
  const a = analysis;
  const v = video;
  if (!a || !v) return;
  const p = a.probe;
  if (v.paused) return void p.dropped_paused++;
  if (ad) {
    // The ad's time is not the song's: the anchor is read again after it.
    a.offset = null;
    return void p.dropped_ad++;
  }
  if (waiting) return void p.dropped_waiting++;
  if (a.offset === null || !Number.isFinite(at)) return;
  const len = samples.length / a.sr;
  // Blocks are lost whole, so the clock goes on from the last one by whole blocks: the stamps'
  // jitter (the ScriptProcessor's is read late, on the main thread) never moves the frames, and an
  // earlier stamp moves the grid back to it.
  let start = at;
  if (a.next !== null) {
    const k = Math.max(0, Math.floor((at - a.next) / len + 0.25));
    p.gaps += k;
    start = Math.min(at, a.next + k * len);
  }
  a.next = start + len;
  const nyquist = a.sr / 2;
  const t0 = start + a.offset;
  for (let i = 0; i < samples.length; i++) {
    a.t = t0 + i / a.sr;
    a.ring[a.pos] = samples[i];
    a.pos = (a.pos + 1) % a.ring.length;
    if (++a.sinceHop >= A.HOP) {
      a.sinceHop = 0;
      frame(a, nyquist);
    }
    if (++a.sinceChroma >= A.CHROMA_EVERY_S * a.sr) {
      a.sinceChroma = 0;
      if (inBeatWindow(a)) chromaFrame(a);
    }
  }
  a.t = t0 + samples.length / a.sr;
  if (analysis === a && t0 >= A.MAX_BINS * A.BIN_S && !inBeatWindow(a)) dropTap();
};
const inBeatWindow = (a) => a.onsetFrom !== null && a.t - a.onsetFrom < A.BEAT_S;

// One 1024-sample frame every 512 samples: band levels for the envelope and the onset strength.
const frame = (a, nyquist) => {
  const mag = spectrum(a.ring, a.pos, A.FRAME);
  const n = A.FRAME;
  // Mean square per band (Parseval with the Hann window: sum of w^2 is 3n/8).
  const norm = 2 / (n * ((3 * n) / 8));
  let low = 0;
  let mid = 0;
  let high = 0;
  for (let k = 1; k < mag.length; k++) {
    const f = (k * nyquist) / mag.length;
    const p = mag[k] * mag[k] * norm;
    if (f < 250) low += p;
    else if (f < 4000) mid += p;
    else high += p;
  }
  const bin = Math.floor(a.t / A.BIN_S);
  if (bin >= 0 && bin < a.bins.length / 4) {
    a.bins[bin * 4] += low;
    a.bins[bin * 4 + 1] += mid;
    a.bins[bin * 4 + 2] += high;
    a.bins[bin * 4 + 3] += 1;
    a.covered = Math.max(a.covered, bin + 1);
  }
  const db = 10 * Math.log10(low + mid + high + 1e-12) + 3.01;
  if (db > A.SILENCE_DB && a.soundAt === null) {
    a.soundAt = a.t;
    a.onsetFrom = a.t;
  }
  // The onset strength (spectral flux of the log magnitudes) at this frame's time, the whole track.
  const lm = a.lmNext === 0 ? a.lmA : a.lmB;
  a.lmNext = 1 - a.lmNext;
  for (let k = 1; k < mag.length; k++) lm[k] = Math.log1p(100 * mag[k]);
  const idx = Math.round(a.t * a.fps);
  if (a.prev && a.soundAt !== null && idx >= 0 && idx < a.onsets.length) {
    let flux = 0;
    for (let k = 1; k < lm.length; k++) flux += Math.max(0, lm[k] - a.prev[k]);
    a.onsets[idx] = Math.max(a.onsets[idx], flux);
    a.onsetsTo = Math.max(a.onsetsTo, idx + 1);
  }
  a.prev = lm;
};

const chromaFrame = (a) => {
  const mag = spectrum(a.ring, a.pos, A.CHROMA);
  const df = a.sr / A.CHROMA;
  for (let k = Math.ceil(65 / df); k < Math.min(mag.length, 2000 / df); k++) {
    const midi = 69 + 12 * Math.log2((k * df) / 440);
    a.chroma[((Math.round(midi) % 12) + 12) % 12] += mag[k];
  }
  a.chromaFrames++;
};

// Our own forward seek over silence (skip_silence): the skipped time counts as silent.
// The anchor is read again once the seek lands, with no jump counted.
const skipAnalysis = (to) => {
  if (analysis && to > analysis.t) analysis.offset = null;
};

const finish = (a) => {
  const bins = a.covered;
  if (bins < 10) return null;
  const bytes = new Uint8Array(bins * 3);
  const toByte = (p, frames) => {
    const db = frames ? 10 * Math.log10(p / frames + 1e-12) + 3.01 : -60;
    return Math.round(((Math.min(0, Math.max(-60, db)) + 60) / 60) * 255);
  };
  let first = null;
  let last = null;
  const levels = new Float32Array(bins);
  for (let b = 0; b < bins; b++) {
    const frames = a.bins[b * 4 + 3];
    for (let band = 0; band < 3; band++) bytes[b * 3 + band] = toByte(a.bins[b * 4 + band], frames);
    const sum = a.bins[b * 4] + a.bins[b * 4 + 1] + a.bins[b * 4 + 2];
    const db = frames ? 10 * Math.log10(sum / frames + 1e-12) + 3.01 : -Infinity;
    levels[b] = db;
    if (db > A.SILENCE_DB) {
      first ??= b;
      last = b;
    }
  }
  let b64 = '';
  for (let i = 0; i < bytes.length; i += 3000) b64 += String.fromCharCode(...bytes.subarray(i, i + 3000));
  const ms = (x) => Math.round(x * 1000);
  const durationMs = Math.floor(a.duration * 1000);
  const facts = {
    v: A.VERSION,
    id: a.id,
    duration_s: Math.round(a.duration * 1000) / 1000,
    lead_in_ms: a.leadLost ? 0 : Math.min(durationMs, ms((first ?? 0) * A.BIN_S)),
    envelope: btoa(b64),
  };
  // The end is known only if it was heard.
  if (last !== null && a.t >= a.duration - 0.5) {
    facts.tail_ms = Math.max(facts.lead_in_ms, Math.min(durationMs, ms((last + 1) * A.BIN_S)));
    // A fade-out of its own: the last moment within 15 dB of the median level, if over 3 s before the tail.
    const heard = levels.filter((db) => db > A.SILENCE_DB).sort();
    const loud = heard[Math.floor(heard.length / 2)] - 15;
    let b = last;
    while (b > 0 && !(levels[b] > loud)) b--;
    const fadeMs = ms((b + 1) * A.BIN_S);
    if (fadeMs < facts.tail_ms - 3000 && fadeMs >= facts.lead_in_ms) facts.fade_ms = fadeMs;
  }
  if (a.beatOk) Object.assign(facts, tempo(a));
  if (a.chromaFrames >= 20) Object.assign(facts, key(a.chroma));
  return facts;
};

// Tempo: the first 60 s of sound autocorrelated, weighted toward 120 BPM (one octave either way),
// picks the period; a comb over the whole track then refines it within ±2% and sets the phase.
const tempo = (a) => {
  if (a.onsetFrom === null) return {};
  const fps = a.fps;
  const from = Math.max(0, Math.round(a.onsetFrom * fps));
  const head = a.onsets.subarray(from, Math.max(from, Math.min(a.onsetsTo, from + Math.round(A.BEAT_S * fps))));
  if (head.length / fps < A.MIN_BEAT_S) return {};
  const mean = head.reduce((s, x) => s + x, 0) / head.length;
  const o = Array.from(head, (x) => Math.max(0, x - mean));
  const lo = Math.floor((fps * 60) / 200);
  const hi = Math.ceil((fps * 60) / 60);
  const r = new Float64Array(hi + 2);
  for (let lag = lo - 1; lag <= hi + 1; lag++) {
    let s = 0;
    for (let i = 0; i + lag < o.length; i++) s += o[i] * o[i + lag];
    r[lag] = s;
  }
  let best = -1;
  let bestScore = -Infinity;
  for (let lag = lo; lag <= hi; lag++) {
    const bpm = (60 * fps) / lag;
    const score = r[lag] * Math.exp(-0.5 * Math.pow(Math.log2(bpm / 120), 2));
    if (score > bestScore && r[lag] >= r[lag - 1] && r[lag] >= r[lag + 1]) {
      bestScore = score;
      best = lag;
    }
  }
  if (best < 0 || !(bestScore > 0)) return {};
  const [r0, r1, r2] = [r[best - 1], r[best], r[best + 1]];
  const shift = r0 - 2 * r1 + r2 ? (0.5 * (r0 - r2)) / (r0 - 2 * r1 + r2) : 0;
  const coarse = best + Math.max(-0.5, Math.min(0.5, shift));
  // The whole track from the first sound: each hop's strength or its neighbours' (a beat may land
  // between two hops), over the mean.
  const all = a.onsets.subarray(from, Math.max(from, a.onsetsTo));
  const allMean = all.reduce((s, x) => s + x, 0) / Math.max(1, all.length);
  const w = new Float32Array(all.length);
  for (let i = 0; i < all.length; i++) w[i] = Math.max(0, Math.max(all[i], all[i - 1] || 0, all[i + 1] || 0) - allMean);
  // The comb of period p (hops): the mean strength on its beats at the best phase.
  const sumAt = (p, ph) => {
    let s = 0;
    for (let x = ph; x < w.length - 0.5; x += p) s += w[Math.round(x)];
    return s;
  };
  const comb = (p) => {
    let score = -1;
    let phase = 0;
    for (let ph = 0; ph < p; ph++) {
      const s = sumAt(p, ph);
      if (s > score) {
        score = s;
        phase = ph;
      }
    }
    return { p, phase, score: score / Math.max(1, Math.floor(w.length / p)) };
  };
  // Within ±2% of the coarse period, in steps of 0.2% and then 0.02% around the best.
  let fit = comb(coarse);
  const search = (center, span, step) => {
    for (let r = -span; r <= span + 1e-9; r += step) {
      const c = comb(center * (1 + r));
      if (c.score > fit.score) fit = c;
    }
  };
  search(coarse, A.REFINE, A.REFINE / 10);
  search(fit.p, A.REFINE / 10, A.REFINE / 100);
  const period = fit.score > 0 ? fit.p : coarse;
  // The phase between hops, from the comb on either side of the best.
  let phase = fit.phase;
  if (fit.score > 0) {
    const [l, c, r] = [sumAt(period, (phase - 1 + period) % period), sumAt(period, phase), sumAt(period, phase + 1)];
    const d = l - 2 * c + r;
    if (d < 0) phase += Math.max(-0.5, Math.min(0.5, (0.5 * (l - r)) / d));
  }
  const bpm = Math.round(((60 * fps) / period) * 100) / 100;
  const beatS = 60 / bpm;
  const first = (from + phase) / fps;
  return { bpm, beat_offset_ms: Math.round((((first % beatS) + beatS) % beatS) * 1000) };
};

// The key whose profile correlates best with the chroma; also on the Camelot wheel.
const key = (chroma) => {
  const corr = (x, y) => {
    const mx = x.reduce((s, v) => s + v, 0) / 12;
    const my = y.reduce((s, v) => s + v, 0) / 12;
    let n = 0;
    let dx = 0;
    let dy = 0;
    for (let i = 0; i < 12; i++) {
      n += (x[i] - mx) * (y[i] - my);
      dx += (x[i] - mx) ** 2;
      dy += (y[i] - my) ** 2;
    }
    return dx && dy ? n / Math.sqrt(dx * dy) : -1;
  };
  let best = null;
  for (let tonic = 0; tonic < 12; tonic++) {
    for (const [mode, profile] of [['major', MAJOR], ['minor', MINOR]]) {
      const rotated = profile.map((_, i) => profile[(i - tonic + 12) % 12]);
      const c = corr(chroma, rotated);
      if (!best || c > best.c) best = { tonic, mode, c };
    }
  }
  if (!best || best.c <= 0) return {};
  // Camelot: C major is 8B and each fifth up adds one; a minor key sits with its relative major.
  const major = best.mode === 'major' ? best.tonic : (best.tonic + 3) % 12;
  const number = ((((major * 7) % 12) + 7) % 12) + 1;
  return { key: `${KEY_NAMES[best.tonic]} ${best.mode}`, camelot: `${number}${best.mode === 'major' ? 'B' : 'A'}` };
};

// --- skip silence (start and end only, never in the middle) ---
//
// Start: with the analysis' lead-in (over 1.5 s), one seek to it; without it, the input level is read
// on each timeupdate (about 4 a second) for the first 15 s, and after 1.5 s under -50 dBFS it seeks
// 2 s on, at most 4 times, stopping at the first sound. End: with the known end of the sound, the
// crossfade already stops there; without a crossfade it seeks to the end once the sound is over (or
// after 1.5 s of silence in the last 20 s, when the end is not known). Never during an ad, and never
// on a track the user has seeked in.

const QUIET = { MIN_LEAD_S: 1.5, FOR_S: 1.5, STEP_S: 2, MAX_STEPS: 4, START_S: 15, END_S: 20 };
let quiet = { userSeek: false, startDone: false, endDone: false, steps: 0, from: null };

const resetQuiet = () => {
  quiet = { userSeek: false, startDone: false, endDone: false, steps: 0, from: null };
  useAnalyser('silence', false);
};
// Whether the input has been under the threshold for long enough (reading the analyser now).
const quietFor = (t, s = QUIET.FOR_S) => {
  const connected = analyserUsers.has('silence');
  useAnalyser('silence', true);
  if (!connected) return false;
  if (level() > A.SILENCE_DB) {
    quiet.from = null;
    return false;
  }
  quiet.from ??= t;
  return t - quiet.from >= s;
};
const skipSilence = (v, t) => {
  if (!on('skip_silence') || quiet.userSeek || ad) return useAnalyser('silence', false);
  const f = facts();
  const end = songLength(v);
  let listening = false;
  if (!quiet.startDone) {
    const lead = f ? f.lead_in_ms / 1000 : 0;
    if (f && !(lead > QUIET.MIN_LEAD_S && t < lead - 0.5)) {
      quiet.startDone = true;
    } else if (f) {
      // The measured lead-in is checked against the sound now: a bad measurement never skips music.
      listening = true;
      if (level() > A.SILENCE_DB && analyserUsers.has('silence')) quiet.startDone = true;
      else if (quietFor(t, 0.5)) {
        quiet.startDone = true;
        seekTo(v, lead - 0.1, true);
      }
    } else if (t > QUIET.START_S || quiet.steps >= QUIET.MAX_STEPS) {
      quiet.startDone = true;
    } else {
      listening = true;
      if (level() > A.SILENCE_DB && analyserUsers.has('silence')) quiet.startDone = true;
      else if (quietFor(t)) {
        quiet.steps++;
        quiet.from = null;
        seekTo(v, t + QUIET.STEP_S, true);
      }
    }
  } else if (!fade && !quiet.endDone && Number.isFinite(end)) {
    if (f?.tail_ms) {
      const tail = f.tail_ms / 1000;
      if (tail < end - 1 && t >= tail) {
        quiet.endDone = true;
        seekTo(v, end - 0.05, true);
      }
    } else if (t >= end - QUIET.END_S && t < end - 1) {
      listening = true;
      if (quietFor(t)) {
        quiet.endDone = true;
        seekTo(v, end - 0.05, true);
      }
    }
  }
  if (!listening) useAnalyser('silence', false);
};

// --- ads ---

let observed = null;
const adObserver = new MutationObserver(() => setAd(adNow()));
const watchPlayer = () => {
  const player = feathertune.dom?.player?.() ?? document.querySelector(SELECTORS.player);
  if (player && player !== observed) {
    adObserver.disconnect();
    adObserver.observe(player, { attributes: true, attributeFilter: ['class'] });
    observed = player;
  }
  setAd(adNow());
};
const setAd = (now) => {
  if (now === ad) return;
  ad = now;
  onAd(now);
  apply();
  visUpdate();
};
// An ad: nothing stays scheduled (apply() brings every parameter back to neutral).
const onAd = (now) => {
  if (!now || !nodes) return;
  held = false;
  armed = false;
  fade = null;
  preview = null;
  pendingIn = null;
  overlapOff();
  resetQuiet();
  sweep.on = false;
  bassCut.on = false;
  // The tempo effect never touches an ad.
  if (rateBack) {
    rateBack = null;
    if (video) video.playbackRate = 1;
  }
  nodes.master.gain.cancelAndHoldAtTime(ctx.currentTime);
  nodes.sweep.frequency.cancelAndHoldAtTime(ctx.currentTime);
  stopEcho(true);
  stopAnalysis(false);
};

// --- mix buttons ---
//
// In a playlist whose mix is on (data.mixes), a small button between two rows (of the playlist page
// and of the queue) opens the Mix tab on that pair through `mix_open`; it is marked when the pair was
// edited. The buttons are redrawn when the data changes, on the site's navigation and when the rows
// change (an observer per list, settled for 300 ms), never on a timer.

const BUTTON_CLASS = 'feathertune-mix';
const rowId = (row) => {
  const id = row.data?.videoId;
  if (typeof id === 'string') return id;
  const href = row.querySelector(SELECTORS.rowLink)?.getAttribute('href') || '';
  return new URLSearchParams(href.split('?')[1] || '').get('v');
};
const pageList = () => new URLSearchParams(location.search).get('list');

const renderButtons = () => {
  const scopes = [
    [SELECTORS.listRows, pageList()],
    [SELECTORS.queueRows, data?.list || pageList()],
  ];
  const valid = (x) => typeof x === 'string' && /^[A-Za-z0-9_-]{11}$/.test(x);
  const labels = data?.labels || {};
  const text = (s, fallback) => (typeof s === 'string' ? s.slice(0, 80) : fallback);
  const autoLabel = `⇄ ${text(labels.auto, 'Auto')}`;
  const editedLabel = `⇄ ${text(labels.edited, 'Edited')}`;
  const titleLabel = text(labels.edit, 'Edit the transition between these tracks');
  for (const [selector, list] of scopes) {
    const edited = list && data?.mixes?.[list];
    if (!Array.isArray(edited)) {
      for (const b of document.querySelectorAll(`${selector} > .${BUTTON_CLASS}`)) b.remove();
      continue;
    }
    const rows = [...document.querySelectorAll(selector)];
    rows.forEach((row, i) => {
      let button = row.querySelector(`:scope > .${BUTTON_CLASS}`);
      const from = rowId(row);
      const to = rows[i + 1] && rowId(rows[i + 1]);
      if (!valid(from) || !valid(to) || from === to) {
        button?.remove();
        return;
      }
      if (!button) {
        button = document.createElement('button');
        button.className = BUTTON_CLASS;
        button.type = 'button';
        button.addEventListener('mousedown', (e) => e.stopPropagation(), true);
        button.addEventListener('click', (e) => {
          e.preventDefault();
          e.stopPropagation();
          const { list, from, to } = button.dataset;
          window.__TAURI_INTERNALS__?.invoke('mix_open', { list, from, to }).catch(() => {});
        });
        row.append(button);
      }
      const mark = edited.includes(`${from}>${to}`);
      Object.assign(button.dataset, { list, from, to });
      button.classList.toggle('edited', mark);
      const label = mark ? editedLabel : autoLabel;
      if (button.textContent !== label) button.textContent = label;
      if (button.title !== titleLabel) button.title = titleLabel;
    });
  }
  watchRows();
};

let rowsTimer = 0;
// Only the rows' parents are watched (the buttons go inside the rows, so they do not count).
const rowsObserver = new MutationObserver(() => {
  clearTimeout(rowsTimer);
  rowsTimer = setTimeout(renderButtons, 300);
});
const watchedRows = new WeakSet();
const watchRows = () => {
  for (const selector of [SELECTORS.listRows, SELECTORS.queueRows]) {
    const parent = document.querySelector(selector)?.parentElement;
    if (!parent || watchedRows.has(parent)) continue;
    watchedRows.add(parent);
    rowsObserver.observe(parent, { childList: true });
  }
};
document.addEventListener('yt-navigate-finish', () => setTimeout(renderButtons, 300));

// --- visualizer ---
//
// Bars or a wave under the artwork on the expanded player page, in the theme's accent color. One
// requestAnimationFrame loop, only while the player page is open (and not hidden by immersive mode or
// stage), the page visible, the window focused and the music playing (no ad); the analyser is connected
// only meanwhile. Stopped, the last frame stays; an ad or hiding clears the canvas backing store.

const VIS_BARS = 48;
const vis = {
  canvas: null,
  g: null,
  raf: 0,
  bytes: null,
  color: '#fff',
  frames: 0,
  skip: 0,
  w: 0,
  h: 0,
  bins: null,
  binKey: '',
};
let cachedLayout = null;
const getLayout = () =>
  cachedLayout?.isConnected ? cachedLayout : (cachedLayout = document.querySelector(SELECTORS.layout));
const playerOpen = () => !!getLayout()?.hasAttribute(SELECTORS.playerOpenAttr);
const isImmersive = () => document.documentElement.hasAttribute('data-feathertune-immersive');
const visConditions = () =>
  on('visualizer') &&
  !ad &&
  !!video &&
  !video.paused &&
  playerOpen() &&
  !isImmersive() &&
  document.visibilityState === 'visible' &&
  document.hasFocus() &&
  !feathertune.covered;
const visWanted = () => !!nodes && visConditions();

// Only create the Web Audio graph (and its real-time rendering thread) when an effect, analysis,
// crossfade, silence skip or visible visualizer actually requires audio processing right now.
const needsGraph = () => {
  if (!data) return false;
  if (on('crossfade') || on('track_analysis') || on('skip_silence')) return true;
  if (eqGains().some((g) => g !== 0)) return true;
  if (compressor()) return true;
  if (on('sound_effects') && Array.isArray(data.effects) && data.effects.length > 0) return true;
  if (visConditions()) return true;
  return false;
};
const ensureGraph = (v = video) => {
  if (off || !v) return false;
  if (!ctx) {
    if (!needsGraph()) return false;
    createGraph(v);
  } else {
    if (!sources.has(v)) createGraph(v);
    ensureWorklet();
  }
  return !!nodes;
};

const visResize = new ResizeObserver((entries) => {
  const r = entries[0]?.contentRect;
  if (r) {
    vis.w = r.width;
    vis.h = r.height;
  }
});

const ensureVisBins = (sampleRate, fftSize) => {
  const key = `${sampleRate}:${fftSize}`;
  if (vis.binKey === key && vis.bins) return vis.bins;
  const bin = sampleRate / fftSize;
  const out = new Uint16Array(VIS_BARS * 2);
  for (let i = 0; i < VIS_BARS; i++) {
    const lo = Math.max(1, Math.floor((40 * Math.pow(400, i / VIS_BARS)) / bin));
    const hi = Math.max(lo + 1, Math.floor((40 * Math.pow(400, (i + 1) / VIS_BARS)) / bin));
    out[i * 2] = lo;
    out[i * 2 + 1] = hi;
  }
  vis.binKey = key;
  vis.bins = out;
  return out;
};

const visCanvas = () => {
  const box = document.querySelector(SELECTORS.artwork);
  if (!box) return null;
  if (!vis.canvas) {
    vis.canvas = document.createElement('canvas');
    vis.canvas.className = 'feathertune-visualizer';
    vis.canvas.setAttribute('aria-hidden', 'true');
    vis.g = vis.canvas.getContext('2d');
    visResize.observe(vis.canvas);
  }
  if (vis.canvas.parentElement !== box) box.append(vis.canvas);
  return vis.canvas;
};
const visColor = () => {
  const accent = getComputedStyle(document.documentElement).getPropertyValue('--feathertune-accent').trim();
  vis.color = accent || '#fff';
};

const visUpdate = () => {
  if (!nodes && visConditions()) ensureGraph(video);
  const want = visWanted();
  if (want && !vis.raf && visCanvas()) {
    useAnalyser('visualizer', true);
    visColor();
    vis.canvas.hidden = false;
    vis.w = vis.canvas.clientWidth;
    vis.h = vis.canvas.clientHeight;
    vis.raf = requestAnimationFrame(visFrame);
  } else if (!want) {
    if (vis.raf) {
      cancelAnimationFrame(vis.raf);
      vis.raf = 0;
    }
    useAnalyser('visualizer', false);
  }
  if (
    vis.canvas &&
    (ad || !on('visualizer') || !playerOpen() || isImmersive() || feathertune.covered || document.hidden)
  ) {
    vis.canvas.hidden = true;
    if (vis.canvas.width || vis.canvas.height) vis.canvas.width = vis.canvas.height = 0;
  }
};

const visFrame = () => {
  vis.raf = 0;
  if (!visWanted()) return visUpdate();
  // With the light effects (core/page.js), every other frame only (about 30 a second).
  if (feathertune.perf?.light() && ++vis.skip % 2) {
    vis.raf = requestAnimationFrame(visFrame);
    return;
  }
  const c = vis.canvas;
  const dpr = window.devicePixelRatio || 1;
  const w = Math.round(vis.w * dpr);
  const h = Math.round(vis.h * dpr);
  if (!w || !h) {
    vis.raf = requestAnimationFrame(visFrame);
    return;
  }
  if (c.width !== w || c.height !== h) {
    c.width = w;
    c.height = h;
  }
  // The theme may change with the track: read again now and then.
  if (++vis.frames % 120 === 0) visColor();
  const a = nodes.analyser;
  vis.bytes ||= new Uint8Array(a.frequencyBinCount);
  const g = vis.g;
  g.clearRect(0, 0, w, h);
  g.fillStyle = vis.color;
  g.strokeStyle = vis.color;
  if (data?.visualizer === 'wave') {
    a.getByteTimeDomainData(vis.bytes);
    g.lineWidth = 2 * dpr;
    g.globalAlpha = 0.9;
    g.beginPath();
    const n = vis.bytes.length;
    for (let i = 0; i < n; i += 4) g.lineTo((i / (n - 1)) * w, (vis.bytes[i] / 255) * h);
    g.stroke();
  } else {
    a.getByteFrequencyData(vis.bytes);
    // Log-spaced bands from ~40 Hz to ~16 kHz (precomputed per sampleRate/fftSize).
    const bins = ensureVisBins(ctx.sampleRate, a.fftSize);
    const gap = 2 * dpr;
    const bw = (w - gap * (VIS_BARS - 1)) / VIS_BARS;
    g.globalAlpha = 0.85;
    const len = vis.bytes.length;
    for (let i = 0; i < VIS_BARS; i++) {
      const lo = bins[i * 2];
      const hi = bins[i * 2 + 1];
      let peak = 0;
      for (let k = lo; k < hi && k < len; k++) {
        const b = vis.bytes[k];
        if (b > peak) peak = b;
      }
      const bh = Math.max(dpr, (peak / 255) * h);
      g.fillRect(i * (bw + gap), h - bh, bw, bh);
    }
  }
  g.globalAlpha = 1;
  vis.raf = requestAnimationFrame(visFrame);
};

let layoutWatched = null;
const layoutObserver = new MutationObserver(() => visUpdate());
const watchLayout = () => {
  const layout = getLayout();
  if (!layout || layout === layoutWatched) return;
  layoutObserver.disconnect();
  layoutObserver.observe(layout, { attributes: true, attributeFilter: [SELECTORS.playerOpenAttr] });
  layoutWatched = layout;
};
const watchHtmlOverlays = () => {
  const root = document.documentElement;
  if (!root) {
    document.addEventListener('DOMContentLoaded', watchHtmlOverlays, { once: true });
    return;
  }
  new MutationObserver(() => visUpdate()).observe(root, {
    attributes: true,
    attributeFilter: ['data-feathertune-immersive', 'data-feathertune-stage'],
  });
};
watchHtmlOverlays();
document.addEventListener('visibilitychange', visUpdate);
window.addEventListener('focus', visUpdate);
window.addEventListener('blur', visUpdate);

feathertune.onGc?.(() => {
  if (!vis.raf) {
    vis.bytes = null;
    if (vis.canvas && (vis.canvas.width || vis.canvas.height)) vis.canvas.width = vis.canvas.height = 0;
  }
  if (!analysis) fftTables.clear();
});

// --- media events ---

const onMedia = (e) => {
  const v = e.target;
  if (!(v instanceof HTMLVideoElement) || !v.closest(SELECTORS.player)) return;
  video = v;
  watchPlayer();
  watchLayout();
  if (off) return;
  if (e.type === 'play' || e.type === 'playing') ensureGraph(v);
  if (e.type === 'play' || e.type === 'pause' || e.type === 'playing') visUpdate();
  if (!ctx || !sources.has(v)) return;
  switch (e.type) {
    case 'play':
      clearTimeout(suspendTimer);
      if (ctx.state === 'suspended') ctx.resume().catch(() => {});
      break;
    case 'pause':
      // The audio clock goes on until the context is suspended: read the anchor again on `playing`.
      if (analysis) analysis.offset = null;
      holdFade();
      clearTimeout(suspendTimer);
      suspendTimer = setTimeout(() => video?.paused && ctx.suspend().catch(() => {}), SUSPEND_MS);
      break;
    case 'ratechange':
      holdFade();
      if (v.playbackRate !== 1) stopAnalysis(false);
      break;
    case 'seeking':
      guard.zeroFrom = null;
      onSeek(v, e.type);
      break;
    case 'seeked':
      onSeek(v, e.type);
      break;
    case 'loadstart':
      ownSeek = null;
      waiting = false;
      break;
    case 'waiting':
      waiting = true;
      guard.zeroFrom = null;
      break;
    case 'loadedmetadata':
    case 'durationchange':
      // A new duration: the fade is planned again, in place (a gapless queue changes it near the end).
      if (!armed) fade = planFade(v);
      if (analysis && complete(factsFor(analysis.id))) stopAnalysis(false);
      break;
    case 'playing':
      // After a pause or a stall (the samples meanwhile were dropped): the anchor read again.
      reanchor(v, waiting ? 'stall' : 'resume');
      waiting = false;
      onTime(v);
      break;
    case 'timeupdate':
      if (e.type === 'timeupdate') checkGuard(v);
      onTime(v);
      break;
  }
};
for (const type of ['play', 'pause', 'playing', 'waiting', 'timeupdate', 'loadstart', 'loadedmetadata', 'durationchange', 'seeking', 'seeked', 'ratechange']) {
  document.addEventListener(type, onMedia, true);
}

feathertune.audio = Object.freeze({
  set: (d) => {
    data = d;
    if (off) return;
    if (analysis && complete(factsFor(analysis.id))) stopAnalysis(false);
    // New crossfade settings: planned again (any fade or overlap under way is cut if the plugin went off).
    if (nodes && !on('crossfade')) {
      overlapOff();
      if (armed || held) cancelFade();
      fade = null;
    }
    // Settings arrived after the first play, or an effect was turned on mid-song: attach lazily if needed.
    const playing =
      (video?.isConnected && !video.paused ? video : null) ??
      [...document.querySelectorAll('video')].find((v) => !v.paused);
    if (playing) {
      video = playing;
      watchPlayer();
      watchLayout();
      ensureGraph(playing);
    } else if (ctx) {
      ensureWorklet();
    }
    // In place: the transition voice reads `fade`, and a command in this same call needs it.
    if (!armed) fade = nodes && video ? planFade(video) : null;
    apply();
    runCommand(d?.command);
    renderButtons();
    visUpdate();
  },
  // The stage (injections/stage/) while it plays without the track's analysis: `level(true)` keeps the
  // analyser connected and gives the input's level now (dBFS), `level(false)` lets it go (also called when
  // the stage stops covering the page, so the visualizer, stopped under it, starts again). Null without a graph.
  level: (wanted) => {
    if (off) return null;
    if (wanted && !nodes) {
      const v = video?.isConnected ? video : feathertune.dom?.video?.() ?? document.querySelector('video');
      if (v) {
        video = v;
        watchPlayer();
        createGraph(v);
      }
    }
    if (!nodes) return null;
    useAnalyser('stage', !!wanted);
    if (!wanted) visUpdate();
    return wanted ? level() : null;
  },
  // The transition voice (deck.rs) reads this through ExecuteScript: the track and its time (with the
  // wall clock they were read at), the fade this page plans and the chain the voice must copy.
  deck: () => {
    const v = video;
    const c = compressor();
    const live = !!fade && !ad && !!nodes;
    return {
      id: currentId() ?? null,
      t: v ? songTime(v) : 0,
      rate: v ? v.playbackRate : 1,
      paused: v ? v.paused : true,
      volume: v ? v.volume : 1,
      muted: v ? v.muted : false,
      ad,
      error: !!v?.error,
      wall: wall(),
      out: live ? fade.out : null,
      dur: live ? fade.dur : null,
      curve: live ? fade.curveName : null,
      echo: live && fade.echo,
      filter: live && fade.filter,
      bass_swap: live && fade.bass_swap,
      tempo: live && fade.tempo,
      mode: live ? fade.mode : null,
      to: fade?.to ?? null,
      length: v ? songLength(v) : null,
      armed,
      faded,
      latency: ctx ? (ctx.baseLatency || 0) + (ctx.outputLatency || 0) : 0,
      chain: nodes
        ? {
            eq: eqGains(),
            comp: c ? { threshold: c.threshold, knee: c.knee, ratio: c.ratio, attack: c.attack, release: c.release } : null,
            trim: trimGain(),
          }
        : null,
      // A sound effect is not copied by the voice: Rust keeps to the one-player fade meanwhile.
      fx: effectUnits().length > 0,
      overlap: !!overlap,
      swapped: !!overlap?.swapped,
    };
  },
  // --measure: one line of state.
  probe: () => {
    const state = off ? 'off' : ctx ? ctx.state : 'none';
    return `audio=${state} ctx_ms=${ctx ? Math.round(ctx.currentTime * 1000) : 0} worklet=${worklet} ad=${ad}`;
  },
});
