// The share window. Talks to Rust only through the share_* commands, which only this window may call
// (capabilities/share-window.json). Draws with render.js; encodes videos with export.js.
//
// - Modes: Song (no lines), Lyrics (any lines, up to MAX_PICKS, skips marked) and Video (one run of lines
//   up to MAX_VIDEO_MS). Each mode remembers its template and the choices made on it; a few choices are
//   shared by all (format, mark, translation, video settings). Saved in the profile (share_prefs).
// - The preview is drawn on change only; in Video it plays only while asked and the window is visible.
import { DEFAULTS, FONTS, FORMATS, TEMPLATES, addUserFont, draw, family, size, template } from './render.js';
import { encodeGif, encodeMp4, mp4Config } from './export.js';

const invoke = (cmd, args, options) => window.__TAURI_INTERNALS__.invoke(cmd, args, options);
const $ = (id) => document.getElementById(id);
const el = (tag, className, text) => {
  const e = document.createElement(tag);
  if (className) e.className = className;
  if (text !== undefined) e.textContent = text;
  return e;
};

const MAX_PICKS = 8;
const MAX_VIDEO_MS = 60000;
const MAX_GIF_MS = 20000;
// Kept by every mode and template.
const SHARED = ['format', 'watermark', 'translation', 'fps', 'loop', 'gifWidth', 'gifFps', 'pulse', 'beat'];
const MODE_TEMPLATE = { song: 'cover', lyrics: 'card', video: 'bloom' };

let strings = {};
const t = (s) => strings[s] ?? s;
const tf = (s, ...args) => {
  const parts = t(s).split('{}');
  return parts.reduce((out, part, i) => out + (i - 1 < args.length ? args[i - 1] : '{}') + part);
};
function translatePage() {
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const text = n.nodeValue.trim();
    if (text && strings[text]) n.nodeValue = n.nodeValue.replace(text, strings[text]);
  }
  for (const e of document.querySelectorAll('[placeholder], [aria-label]')) {
    for (const name of ['placeholder', 'aria-label']) {
      const text = e.getAttribute(name);
      if (text && strings[text]) e.setAttribute(name, strings[text]);
    }
  }
  document.title = t(document.title);
}

const clock = (ms) => {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
};

// ---- State ----

let data = null;
let mode = ['song', 'lyrics', 'video'].includes(location.hash.slice(1)) ? location.hash.slice(1) : 'lyrics';
let rows = [];
let picks = [];
let anchor = null;
let prefs = { v: 1, modes: {}, shared: {}, transLang: '', presets: [] };
const translations = new Map();
let translating = '';
const scene = { cache: new Map(), cover: null, coverUrl: null, lines: [], track: {}, sig: '' };
let busy = null;
let videoTime = 0;
let playing = false;
let playStart = 0;
let follow = false;
let followTimer = 0;
let lastSaved = null;

function modePrefs(m = mode) {
  prefs.modes[m] ??= { template: MODE_TEMPLATE[m], user: {} };
  return prefs.modes[m];
}
function opts() {
  const mp = modePrefs();
  const tpl = template(mp.template);
  const o = { ...DEFAULTS, ...tpl.defaults, ...mp.user, ...prefs.shared, template: tpl.id };
  if (mode !== 'lyrics' && o.format === 'card') o.format = 'story';
  return o;
}
let saveTimer = 0;
function savePrefs() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => invoke('share_prefs', { prefs }).catch((e) => status(String(e), true)), 400);
}
// `rebuild`: the option panel shows the value otherwise than the control that changed it.
function setOption(key, value, rebuild = false) {
  if (SHARED.includes(key)) prefs.shared[key] = value;
  else modePrefs().user[key] = value;
  if (rebuild) controlsDirty = true;
  savePrefs();
  changed();
}
function restyled() {
  controlsDirty = true;
  savePrefs();
  changed();
}

// ---- Data ----

function buildRows() {
  const lines = data?.lines || [];
  rows = [];
  lines.forEach((l, i) => {
    if (!l.text.trim()) return;
    const next = lines.slice(i + 1).find((n) => n.ms > l.ms);
    const endMs = l.end > l.ms ? l.end : next ? next.ms : l.ms + 4000;
    rows.push({ i, ms: l.ms, endMs, text: l.text.trim(), words: l.words, shown: l.translation });
  });
}

function pickNow() {
  picks = [];
  anchor = null;
  const at = rows.findLastIndex((r) => r.ms <= (data?.position ?? 0));
  if (at < 0 || mode === 'song') return;
  picks = [at];
  anchor = at;
  if (mode === 'video') {
    // The line playing and the next ones, about 12 seconds.
    for (let j = at + 1; j < rows.length && rows[j].endMs - rows[at].ms < 12000; j++) picks.push(j);
  }
}

async function load(keepPicks) {
  let d;
  try {
    d = await invoke('share_get');
  } catch (e) {
    status(String(e), true);
    return;
  }
  const sameTrack = data && d.track && data.track && d.track.key === data.track.key;
  const sameLines = sameTrack && (data.lines?.length || 0) === (d.lines?.length || 0);
  data = d;
  if (d.prefs && !keepPicks) prefs = { ...prefs, ...d.prefs, modes: d.prefs.modes || {}, shared: d.prefs.shared || {} };
  strings = d.strings || {};
  buildRows();
  if (!(keepPicks && sameLines)) pickNow();
  if (!sameTrack) translations.clear();
  scene.track = d.track || {};
  scene.colors = d.colors;
  scene.backdrop = d.backdrop;
  scene.labels = { track: t('Track'), artist: t('Artist'), album: t('Album'), items: t('Lines'), length: t('Length'), thanks: t('Thank you for listening') };
  decodeFacts();
  await loadCover(d.cover);
  controlsDirty = true;
  renderAll();
}

async function loadCover(url) {
  if (url === scene.coverUrl) return;
  scene.coverUrl = url;
  scene.cache = new Map();
  scene.cover = null;
  if (!url) return;
  try {
    const img = new Image();
    img.src = url;
    await img.decode();
    // Its center square (video thumbnails are 16:9 with the cover in the middle).
    const side = Math.min(img.naturalWidth, img.naturalHeight);
    const c = new OffscreenCanvas(side, side);
    c.getContext('2d').drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, 0, 0, side, side);
    scene.cover = c;
  } catch {
    scene.cover = null;
  }
}

// The envelope's energy per 100 ms, 0–1 between the song's own 10th and 90th percentiles.
let energy = null;
function decodeFacts() {
  energy = null;
  const env = data?.facts?.envelope;
  if (!env) return;
  try {
    const b = Uint8Array.from(atob(env), (c) => c.charCodeAt(0));
    const n = Math.floor(b.length / 3);
    const e = new Float32Array(n);
    for (let i = 0; i < n; i++) e[i] = b[i * 3] * 0.6 + b[i * 3 + 1] * 0.4;
    const sorted = Array.from(e).sort((x, y) => x - y);
    const lo = sorted[Math.floor(n * 0.1)] ?? 0;
    const hi = sorted[Math.floor(n * 0.9)] ?? 1;
    for (let i = 0; i < n; i++) e[i] = Math.min(1, Math.max(0, (e[i] - lo) / Math.max(1, hi - lo)));
    energy = e;
  } catch {
    energy = null;
  }
}
function anim(tMs, o) {
  const clip = clipRange();
  let en = 0;
  if (energy && o.pulse) {
    const f = tMs / 100;
    const i = Math.max(0, Math.min(energy.length - 2, Math.floor(f)));
    en = energy[i] + (energy[i + 1] - energy[i]) * Math.min(1, Math.max(0, f - i));
  }
  let beat = 0;
  const bpm = data?.facts?.bpm;
  if (bpm && o.beat) {
    const period = 60000 / bpm;
    const phase = ((((tMs - (data.facts.beat_offset_ms || 0)) % period) + period) % period) / period;
    beat = Math.exp(-phase * 7);
  }
  return { t: tMs, sec: (tMs - clip.start) / 1000, p: (tMs - clip.start) / Math.max(1, clip.end - clip.start), energy: en, beat };
}

// ---- Translation ----

function translationLang(o) {
  if (o.translation === 'off') return '';
  return prefs.transLang || data?.translated || (data?.language === 'pt-BR' ? 'pt' : 'en');
}
function translationOf(row, o) {
  const lang = translationLang(o);
  if (!lang) return null;
  if (lang === data?.translated) return row.shown || null;
  const list = translations.get(lang);
  return list ? list[row.i] || null : null;
}
async function ensureTranslation(o) {
  const lang = translationLang(o);
  if (!lang || lang === data?.translated || translations.has(lang) || translating === lang || !rows.length) return;
  translating = lang;
  status(t('Translating…'));
  try {
    translations.set(lang, await invoke('share_translate', { lang }));
    status('');
  } catch (e) {
    translations.set(lang, []);
    status(String(e), true);
  }
  translating = '';
  changed();
}

// ---- Scene ----

function clipRange() {
  if (!picks.length) return { start: 0, end: 1 };
  const first = rows[picks[0]];
  const last = rows[picks[picks.length - 1]];
  return { start: Math.max(0, first.ms - 600), end: last.endMs + 800 };
}
function updateScene(o) {
  scene.lines =
    mode === 'song'
      ? []
      : picks.map((p, j) => ({
          ms: rows[p].ms,
          endMs: rows[p].endMs,
          text: rows[p].text,
          words: rows[p].words,
          translation: translationOf(rows[p], o),
          gap: j > 0 && p !== picks[j - 1] + 1,
        }));
  scene.sig = JSON.stringify([o, picks, scene.lines.map((l) => l.translation)]);
  // Video layouts depend on the options; drop them when they change.
  for (const k of [...scene.cache.keys()]) if (k.startsWith('vid:') || k.startsWith('bloom:')) if (!k.endsWith(scene.sig)) scene.cache.delete(k);
}

// ---- Fonts ----

const loadedFonts = new Set();
async function ensureFont(o) {
  const fam = family(o.font);
  if (o.font.startsWith('user:') && !loadedFonts.has(o.font)) {
    loadedFonts.add(o.font);
    try {
      const bytes = await invoke('share_font', { name: o.font.slice(5) });
      const face = new FontFace(fam, bytes);
      await face.load();
      document.fonts.add(face);
    } catch (e) {
      status(String(e), true);
    }
  }
  try {
    await document.fonts.load(`${o.italic ? 'italic ' : ''}${o.weight} 40px "${fam}"`);
  } catch {
    // Drawn with the fallback.
  }
}

// ---- Drawing ----

const preview = $('preview');
let frameRequested = false;
function changed() {
  if (frameRequested) return;
  frameRequested = true;
  requestAnimationFrame(async () => {
    frameRequested = false;
    const o = opts();
    await ensureFont(o);
    ensureTranslation(o);
    updateScene(o);
    paint(o);
    renderControls(o);
    scheduleThumbs();
  });
}

function canvasSize(o) {
  const ctx = preview.getContext('2d');
  return size(ctx, scene, o);
}

function paint(o = opts()) {
  const empty = $('empty');
  if (!data?.track) {
    empty.textContent = t('Play something first: the share window works on the track playing.');
    empty.hidden = false;
    preview.hidden = true;
    return;
  }
  empty.hidden = true;
  preview.hidden = false;
  const { w, h } = canvasSize(o);
  const box = $('preview-box').getBoundingClientRect();
  const scale = Math.min((box.width - 8) / w, (box.height - 8) / h);
  const dpr = window.devicePixelRatio || 1;
  const cw = Math.max(1, Math.round(w * scale * dpr));
  const ch = Math.max(1, Math.round(h * scale * dpr));
  if (preview.width !== cw || preview.height !== ch) {
    preview.width = cw;
    preview.height = ch;
    preview.style.width = `${cw / dpr}px`;
    preview.style.height = `${ch / dpr}px`;
  }
  const ctx = preview.getContext('2d', { willReadFrequently: o.duotone || o.dither });
  ctx.setTransform(cw / w, 0, 0, ch / h, 0, 0);
  ctx.clearRect(0, 0, w, h);
  const a = mode === 'video' && picks.length ? anim(videoTime, o) : null;
  draw(ctx, scene, o, w, h, a);
  if (mode === 'video' && o.loop) loopBlend(ctx, o, w, h, videoTime);
}

// The last 0.4 s of a looping clip fades into its first frame.
const LOOP_MS = 400;
let loopCanvas = null;
function loopBlend(ctx, o, w, h, tMs) {
  const clip = clipRange();
  const into = tMs - (clip.end - LOOP_MS);
  if (into <= 0) return;
  if (!loopCanvas || loopCanvas.width !== ctx.canvas.width || loopCanvas.height !== ctx.canvas.height) {
    loopCanvas = new OffscreenCanvas(ctx.canvas.width, ctx.canvas.height);
  }
  const lc = loopCanvas.getContext('2d');
  lc.setTransform(ctx.canvas.width / w, 0, 0, ctx.canvas.height / h, 0, 0);
  draw(lc, scene, o, w, h, anim(clip.start + into, o));
  ctx.save();
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.globalAlpha = Math.min(1, into / LOOP_MS);
  ctx.drawImage(loopCanvas, 0, 0);
  ctx.restore();
}

// Template thumbnails, drawn when idle after a change.
let thumbTimer = 0;
function scheduleThumbs() {
  clearTimeout(thumbTimer);
  thumbTimer = setTimeout(drawThumbs, 350);
}
function drawThumbs() {
  const base = opts();
  for (const b of $('templates').querySelectorAll('button')) {
    const c = b.querySelector('canvas');
    const tpl = template(b.dataset.id);
    const o = { ...DEFAULTS, ...tpl.defaults, ...prefs.shared, translation: base.translation, template: tpl.id, format: 'story', duotone: false, dither: false };
    const w = 1080;
    const h = 1920;
    c.width = 108;
    c.height = 192;
    const ctx = c.getContext('2d');
    ctx.setTransform(c.width / w, 0, 0, c.height / h, 0, 0);
    try {
      draw(ctx, { ...scene, lines: scene.lines.slice(0, 3) }, o, w, h, null);
    } catch {
      // A thumbnail is not worth an error.
    }
  }
}

// ---- Controls ----

const GROUPS = [
  {
    title: 'Background',
    controls: [
      {
        key: 'bg',
        label: 'Background',
        type: 'select',
        options: [
          ['auto', "The template's"],
          ['backdrop', 'Cover gradient'],
          ['solid', 'One color'],
          ['gradient', 'My gradient'],
          ['blur', 'Blurred cover'],
          ['field', 'Color field'],
          ['mosaic', 'Mosaic'],
          ['black', 'Black'],
          ['white', 'White'],
        ],
      },
      { key: 'bgColor', label: 'Color', type: 'color', when: (o) => o.bg === 'solid' || (o.template === 'card' && o.bg === 'auto') },
      { key: 'palette', label: 'Cover colors', type: 'palette', when: () => !!data?.colors },
      { key: 'gradA', label: 'From', type: 'color', when: (o) => o.bg === 'gradient' },
      { key: 'gradB', label: 'To', type: 'color', when: (o) => o.bg === 'gradient' },
      { key: 'gradAngle', label: 'Angle', type: 'range', min: 0, max: 360, step: 5, when: (o) => o.bg === 'gradient' },
    ],
  },
  {
    title: 'Text',
    controls: [
      { key: 'font', label: 'Font', type: 'font' },
      { key: 'size', label: 'Size', type: 'range', min: 0.5, max: 1.8, step: 0.05 },
      { key: 'weight', label: 'Weight', type: 'select', options: [[300, 'Light'], [400, 'Regular'], [500, 'Medium'], [600, 'Semibold'], [700, 'Bold'], [800, 'Extra bold'], [900, 'Black']] },
      { key: 'italic', label: 'Italic', type: 'check' },
      { key: 'stretch', label: 'Width', type: 'select', when: (o) => o.font === 'ft-poster', options: [['ultra-condensed', 'Narrowest'], ['condensed', 'Narrow'], ['normal', 'Normal'], ['expanded', 'Wide'], ['ultra-expanded', 'Widest']] },
      { key: 'align', label: 'Align', type: 'seg', options: [['left', 'Left'], ['center', 'Center'], ['right', 'Right']] },
      { key: 'case', label: 'Case', type: 'seg', options: [['none', 'As written'], ['upper', 'ABC'], ['lower', 'abc']] },
      { key: 'leading', label: 'Line spacing', type: 'range', min: 0.9, max: 1.8, step: 0.02 },
      { key: 'tracking', label: 'Letter spacing', type: 'range', min: -0.06, max: 0.3, step: 0.01 },
      { key: 'textColor', label: 'Text color', type: 'color', auto: true },
    ],
  },
  {
    title: 'Cover and info',
    controls: [
      { key: 'showCover', label: 'Cover', type: 'check' },
      { key: 'coverSize', label: 'Cover size', type: 'range', min: 0.5, max: 1.4, step: 0.05 },
      { key: 'coverRadius', label: 'Corners', type: 'range', min: 0, max: 0.5, step: 0.01 },
      { key: 'showTitle', label: 'Title', type: 'check' },
      { key: 'showArtist', label: 'Artist', type: 'check' },
      { key: 'showAlbum', label: 'Album', type: 'check' },
      { key: 'quote', label: 'Quote mark', type: 'check', when: (o) => ['ink', 'dark', 'paper'].includes(o.template) },
      { key: 'bar', label: 'Bar by the lines', type: 'check', when: (o) => ['ink', 'dark', 'paper'].includes(o.template) },
      { key: 'watermark', label: 'feathertune mark', type: 'check' },
    ],
  },
  {
    title: 'Translation',
    when: () => mode !== 'song',
    controls: [
      { key: 'translation', label: 'Show', type: 'select', options: [['off', 'Off'], ['below', 'Under each line'], ['only', 'Only the translation']] },
      { key: 'transLang', label: 'Language', type: 'language', when: (o) => o.translation !== 'off' },
    ],
  },
  {
    title: 'Effects',
    controls: [
      { key: 'grain', label: 'Film grain', type: 'range', min: 0, max: 1, step: 0.05 },
      { key: 'vignette', label: 'Vignette', type: 'range', min: 0, max: 1, step: 0.05 },
      { key: 'glow', label: 'Text glow', type: 'range', min: 0, max: 1, step: 0.05 },
      { key: 'shadow', label: 'Text shadow', type: 'range', min: 0, max: 1, step: 0.05 },
      { key: 'chroma', label: 'Color split', type: 'check' },
      { key: 'duotone', label: 'Duotone', type: 'check' },
      { key: 'dither', label: 'Dither', type: 'check' },
      { key: 'halftone', label: 'Halftone', type: 'check' },
    ],
  },
  {
    title: 'Animation',
    when: () => mode === 'video',
    controls: [
      {
        key: 'wordStyle',
        label: 'Words',
        type: 'select',
        options: [
          ['karaoke', 'Karaoke fill'],
          ['soft', 'Soft light'],
          ['fade', 'Fade in'],
          ['pop', 'Pop'],
          ['blur', 'Blur to sharp'],
          ['type', 'Typewriter'],
          ['brat', 'Pile up'],
          ['bar', 'Highlight'],
          ['none', 'Still'],
        ],
      },
      { key: 'lineStyle', label: 'Lines', type: 'select', when: (o) => o.template !== 'bloom', options: [['slide', 'Slide'], ['push', 'Push'], ['fade', 'Dissolve'], ['cut', 'Cut']] },
      { key: 'motion', label: 'Background', type: 'select', options: [['flow', 'Flowing'], ['kenburns', 'Slow zoom'], ['none', 'Still']] },
      { key: 'pulse', label: 'Pulse with the music', type: 'check', note: () => (energy ? '' : t('Needs the track measured (Mix tab).')) },
      { key: 'beat', label: 'Bump on the beat', type: 'check', note: () => (data?.facts?.bpm ? '' : t('Needs the track measured (Mix tab).')) },
      { key: 'fps', label: 'Frames per second', type: 'seg', options: [[30, '30'], [60, '60']] },
      { key: 'loop', label: 'Seamless loop', type: 'check' },
      { key: 'gifWidth', label: 'GIF width', type: 'seg', options: [[360, '360'], [480, '480'], [640, '640']] },
      { key: 'gifFps', label: 'GIF frames/s', type: 'seg', options: [[10, '10'], [15, '15'], [20, '20']] },
    ],
  },
];

function control(c, o) {
  const row = el('div', 'control');
  const label = el('label', '', t(c.label));
  const value = el('div', 'value');
  row.append(label, value);
  const id = `opt-${c.key}`;
  label.htmlFor = id;
  const v = c.key === 'transLang' ? translationLang(o) : o[c.key];
  switch (c.type) {
    case 'select':
    case 'font':
    case 'language': {
      const s = el('select');
      s.id = id;
      let options = c.options;
      if (c.type === 'font') options = [...FONTS.map((f) => [f.id, f.label]), ...(data?.fonts || []).map((n) => [`user:${n}`, n])];
      if (c.type === 'language') options = (data?.languages || []).map(([code, name]) => [code, name]);
      for (const [val, text] of options) {
        const op = el('option', '', c.type === 'select' ? t(text) : text);
        op.value = String(val);
        if (String(val) === String(v)) op.selected = true;
        s.append(op);
      }
      s.onchange = () => {
        if (c.key === 'transLang') {
          prefs.transLang = s.value;
          savePrefs();
          changed();
          return;
        }
        const raw = c.options?.find(([val]) => String(val) === s.value)?.[0];
        setOption(c.key, raw ?? s.value);
      };
      value.append(s);
      break;
    }
    case 'range': {
      const r = el('input');
      r.type = 'range';
      r.id = id;
      Object.assign(r, { min: c.min, max: c.max, step: c.step });
      r.value = v;
      r.oninput = () => setOption(c.key, Number(r.value));
      value.append(r);
      break;
    }
    case 'check': {
      const b = el('input');
      b.type = 'checkbox';
      b.id = id;
      b.checked = !!v;
      b.onchange = () => setOption(c.key, b.checked);
      value.append(b);
      const note = c.note?.();
      if (note) value.append(el('span', 'hint', note));
      break;
    }
    case 'seg': {
      const seg = el('div', 'seg');
      for (const [val, text] of c.options) {
        const b = el('button', '', t(text));
        b.type = 'button';
        b.setAttribute('aria-pressed', String(String(val) === String(v)));
        b.onclick = () => setOption(c.key, val, true);
        seg.append(b);
      }
      value.append(seg);
      break;
    }
    case 'color': {
      const input = el('input');
      input.type = 'color';
      input.id = id;
      input.value = /^#[0-9a-f]{6}$/i.test(v) ? v : '#ffffff';
      input.oninput = () => setOption(c.key, input.value);
      value.append(input);
      if (c.auto) {
        const auto = el('label', 'check');
        const box = el('input');
        box.type = 'checkbox';
        box.checked = v === 'auto';
        box.onchange = () => setOption(c.key, box.checked ? 'auto' : input.value);
        input.oninput = () => {
          box.checked = false;
          setOption(c.key, input.value);
        };
        auto.append(box, el('span', '', t('Automatic')));
        value.append(auto);
      }
      break;
    }
    case 'palette': {
      const sw = el('div', 'swatches');
      const cs = data.colors;
      const colors = [...new Set([...(cs.dominant || []), cs.accent, cs.ink, ...(cs.glows || [])].filter(Boolean))];
      for (const col of colors) {
        const b = el('button');
        b.type = 'button';
        b.style.background = col;
        b.title = col;
        b.setAttribute('aria-label', col);
        b.onclick = () => {
          modePrefs().user.bg = 'solid';
          setOption('bgColor', col, true);
        };
        sw.append(b);
      }
      value.append(sw);
      break;
    }
  }
  return row;
}

const openGroups = new Set(['Background', 'Text']);
let controlsKey = '';
// Set when values change from elsewhere than the control itself (a template, a style, a reset).
let controlsDirty = true;
function renderControls(o) {
  // Templates and formats.
  const tl = $('templates');
  if (!tl.childElementCount) {
    for (const tpl of TEMPLATES) {
      const b = el('button');
      b.type = 'button';
      b.dataset.id = tpl.id;
      b.append(el('canvas'), el('span', '', t(tpl.name)));
      b.onclick = () => {
        const mp = modePrefs();
        if (mp.template === tpl.id) return;
        mp.template = tpl.id;
        mp.user = {};
        restyled();
      };
      tl.append(b);
    }
  }
  for (const b of tl.children) b.setAttribute('aria-pressed', String(b.dataset.id === o.template));
  const fl = $('formats');
  fl.replaceChildren();
  for (const [id, f] of Object.entries(FORMATS)) {
    if (id === 'card' && (mode !== 'lyrics' || !template(o.template).auto)) continue;
    const b = el('button', '', t(f.label));
    b.type = 'button';
    b.setAttribute('aria-pressed', String(o.format === id));
    b.onclick = () => setOption('format', id);
    fl.append(b);
  }
  // Option groups: rebuilt only when what they show changes (a control being dragged must stay).
  const visible = GROUPS.filter((g) => !g.when || g.when()).map((g) => g.controls.filter((c) => !c.when || c.when(o)).map((c) => c.key));
  const key = JSON.stringify([mode, o.template, visible, data?.fonts, translationLang(o), energy ? 1 : 0]);
  if (key !== controlsKey || controlsDirty) {
    controlsKey = key;
    controlsDirty = false;
    const focused = document.activeElement?.id;
    const groups = $('groups');
    groups.replaceChildren();
    for (const g of GROUPS) {
      if (g.when && !g.when()) continue;
      const d = el('details');
      d.open = openGroups.has(g.title);
      d.ontoggle = () => (d.open ? openGroups.add(g.title) : openGroups.delete(g.title));
      d.append(el('summary', '', t(g.title)));
      for (const c of g.controls) if (!c.when || c.when(o)) d.append(control(c, o));
      groups.append(d);
    }
    if (focused) $(focused)?.focus();
    renderPresets();
  }
  // Mode tabs, lines, timeline and actions.
  for (const b of document.querySelectorAll('.modes button')) b.setAttribute('aria-selected', String(b.dataset.mode === mode));
  renderLines();
  renderTimeline(o);
  renderActions();
}

function renderPresets() {
  const list = $('presets');
  list.replaceChildren();
  prefs.presets.forEach((p, i) => {
    const li = el('li');
    li.append(el('span', '', p.name));
    const use = el('button', 'small', t('Use'));
    use.type = 'button';
    use.onclick = () => {
      const mp = modePrefs();
      mp.template = p.template;
      mp.user = { ...p.user };
      Object.assign(prefs.shared, p.shared || {});
      restyled();
    };
    const del = el('button', 'ghost small', '✕');
    del.type = 'button';
    del.setAttribute('aria-label', t('Delete'));
    del.onclick = () => {
      prefs.presets.splice(i, 1);
      savePrefs();
      renderPresets();
    };
    li.append(use, del);
    list.append(li);
  });
}

function renderLines() {
  const panel = $('lines-panel');
  panel.hidden = mode === 'song';
  if (mode === 'song') return;
  $('lines-title').textContent = t('Lines');
  const hint = $('lines-hint');
  if (!rows.length) hint.textContent = t('No synced lyrics for this track.');
  else if (mode === 'video') hint.textContent = tf('Click the first line, Shift+click the last (up to {} seconds).', MAX_VIDEO_MS / 1000);
  else hint.textContent = tf('Click lines to add them, Shift+click for a run (up to {}).', MAX_PICKS);
  const list = $('lines');
  const now = rows.findLastIndex((r) => r.ms <= (data?.position ?? 0));
  if (list.childElementCount !== rows.length || list.dataset.key !== (data?.track?.key || '')) {
    list.replaceChildren();
    list.dataset.key = data?.track?.key || '';
    rows.forEach((r, i) => {
      const li = el('li');
      li.dataset.i = i;
      li.append(el('span', 'time', clock(r.ms)));
      const text = el('span', 'text', r.text);
      li.append(text);
      li.onclick = (e) => toggle(i, e.shiftKey);
      list.append(li);
    });
    list.children[now]?.scrollIntoView({ block: 'center' });
  }
  const o = opts();
  for (const li of list.children) {
    const i = Number(li.dataset.i);
    const at = picks.indexOf(i);
    li.classList.toggle('picked', at >= 0);
    li.classList.toggle('now', i === now);
    li.querySelector('.order')?.remove();
    if (at >= 0 && mode === 'lyrics') li.append(el('span', 'order', String(at + 1)));
    const tr = translationOf(rows[i], o);
    let trEl = li.querySelector('.tr');
    if (tr && o.translation !== 'off') {
      if (!trEl) li.querySelector('.text').append((trEl = el('span', 'tr')));
      trEl.textContent = tr;
    } else trEl?.remove();
  }
  const src = data?.source ? tf('Synced lyrics: {}', data.source) + (data.estimated ? ` · ${t('word timing estimated')}` : '') : '';
  $('lines-source').textContent = src;
}

function toggle(i, range) {
  if (mode === 'video') {
    if (range && anchor !== null) {
      const [a, b] = anchor <= i ? [anchor, i] : [i, anchor];
      picks = [];
      for (let j = a; j <= b; j++) {
        if (rows[j].endMs - rows[a].ms > MAX_VIDEO_MS && picks.length) break;
        picks.push(j);
      }
    } else {
      picks = [i];
      anchor = i;
    }
    videoTime = clipRange().start;
  } else if (range && anchor !== null) {
    const [a, b] = anchor <= i ? [anchor, i] : [i, anchor];
    for (let j = a; j <= b && picks.length < MAX_PICKS; j++) if (!picks.includes(j)) picks.push(j);
    picks.sort((x, y) => x - y);
  } else {
    const at = picks.indexOf(i);
    if (at >= 0) picks.splice(at, 1);
    else if (picks.length < MAX_PICKS) picks.push(i);
    else status(tf('Up to {} lines.', MAX_PICKS));
    picks.sort((x, y) => x - y);
    anchor = i;
  }
  changed();
}

function renderTimeline(o) {
  const video = mode === 'video';
  $('timeline').hidden = !video;
  const startAt = $('start-at');
  startAt.hidden = !video || !picks.length;
  if (!video || !picks.length) return;
  const clip = clipRange();
  videoTime = Math.min(Math.max(videoTime, clip.start), clip.end);
  $('scrub').value = String(Math.round(((videoTime - clip.start) / (clip.end - clip.start)) * 1000));
  $('clock').textContent = `${clock(videoTime - clip.start)} / ${clock(clip.end - clip.start)}`;
  $('play').textContent = playing ? '❚❚' : '▶';
  $('play').setAttribute('aria-label', t(playing ? 'Pause' : 'Play'));
  startAt.textContent = tf('No sound in the file: it starts at {} in the song. Add the music from there where you post it.', clock(clip.start));
}

function renderActions() {
  const video = mode === 'video';
  const noTrack = !data?.track;
  const noLines = mode !== 'song' && !picks.length;
  $('copy').hidden = video;
  $('save-png').hidden = video;
  $('save-frame').hidden = !video;
  $('save-gif').hidden = !video;
  $('save-mp4').hidden = !video;
  $('clear').hidden = !picks.length;
  for (const id of ['copy', 'save-png', 'save-frame', 'save-gif', 'save-mp4']) $(id).disabled = !!busy || noTrack || (video && noLines);
  $('cancel').hidden = !busy;
}

function status(text, error = false, reveal = null) {
  const s = $('status');
  s.textContent = text;
  s.classList.toggle('error', error);
  if (reveal) {
    const b = el('button', 'ghost small', t('Show in folder'));
    b.type = 'button';
    b.onclick = () => invoke('share_reveal', { path: reveal }).catch((e) => status(String(e), true));
    s.append(b);
  }
}

// ---- Video preview ----

function tick() {
  if (!playing) return;
  const clip = clipRange();
  videoTime = clip.start + (performance.now() - playStart);
  if (videoTime >= clip.end) {
    if (opts().loop) {
      playStart = performance.now();
      videoTime = clip.start;
    } else {
      videoTime = clip.end;
      playing = false;
    }
  }
  const o = opts();
  paint(o);
  renderTimeline(o);
  if (playing) requestAnimationFrame(tick);
}
function play(on) {
  if (on && !picks.length) return;
  playing = on;
  if (on) {
    const clip = clipRange();
    if (videoTime >= clip.end - 50) videoTime = clip.start;
    playStart = performance.now() - (videoTime - clip.start);
    requestAnimationFrame(tick);
  }
  renderTimeline(opts());
}
async function followPlayer() {
  clearTimeout(followTimer);
  if (!follow || mode !== 'video' || document.hidden) return;
  try {
    const p = await invoke('share_position');
    const clip = clipRange();
    if (p && p.key === data?.track?.key && p.position >= clip.start && p.position <= clip.end) {
      videoTime = p.position;
      if (!p.paused && !playing) play(true);
      else if (p.paused && playing) play(false);
      if (playing) playStart = performance.now() - (videoTime - clip.start);
      else changed();
    }
  } catch {
    // Next time.
  }
  followTimer = setTimeout(followPlayer, 1000);
}

// ---- Export ----

function fileName(suffix) {
  const tr = data?.track || {};
  const base = [tr.artist, tr.title].filter(Boolean).join(' - ') || 'feathertune';
  return encodeURIComponent(suffix ? `${base} ${suffix}` : base);
}

// The picture at full size, as PNG bytes.
async function picture(o, tMs = null) {
  const probe = new OffscreenCanvas(8, 8).getContext('2d');
  const { w, h } = size(probe, scene, o);
  const c = new OffscreenCanvas(w, h);
  const ctx = c.getContext('2d', { willReadFrequently: o.duotone || o.dither });
  ctx.fillStyle = '#000';
  ctx.fillRect(0, 0, w, h);
  draw(ctx, scene, o, w, h, tMs === null ? null : anim(tMs, o));
  const blob = await c.convertToBlob({ type: 'image/png' });
  return new Uint8Array(await blob.arrayBuffer());
}

async function run(label, job) {
  if (busy) return;
  busy = { cancelled: false };
  play(false);
  renderActions();
  status(label);
  try {
    await job(busy);
  } catch (e) {
    status(String(e?.message || e), true);
  } finally {
    busy = null;
    renderActions();
  }
}

async function save(kind, bytes, suffix) {
  const path = await invoke('share_save', bytes, { headers: { 'x-kind': kind, 'x-name': fileName(suffix) } });
  lastSaved = path;
  status(t('Saved to Downloads.'), false, path);
}

function startSuffix() {
  const s = Math.floor(clipRange().start / 1000);
  return `(${Math.floor(s / 60)}m${String(s % 60).padStart(2, '0')}s)`;
}

function frameMaker(o, w, h, fps, outW = w, outH = h) {
  const c = new OffscreenCanvas(outW, outH);
  const ctx = c.getContext('2d', { willReadFrequently: true });
  const clip = clipRange();
  return async (i) => {
    const tMs = clip.start + (i * 1000) / fps;
    ctx.setTransform(outW / w, 0, 0, outH / h, 0, 0);
    ctx.fillStyle = '#000';
    ctx.fillRect(0, 0, w, h);
    draw(ctx, scene, o, w, h, anim(tMs, o));
    if (o.loop) loopBlend(ctx, o, w, h, tMs);
    return c;
  };
}

$('copy').onclick = () =>
  run(t('Copying…'), async () => {
    await invoke('share_copy', await picture(opts()));
    status(t('Copied: paste it in a chat or a post.'));
  });
$('save-png').onclick = () =>
  run(t('Saving…'), async () => {
    await save('png', await picture(opts()), mode === 'lyrics' ? `(${t('lyrics')})` : '');
  });
$('save-frame').onclick = () =>
  run(t('Saving…'), async () => {
    await save('png', await picture(opts(), videoTime), startSuffix());
  });
$('save-mp4').onclick = () =>
  run(t('Preparing the video…'), async (job) => {
    const o = opts();
    const { w, h } = FORMATS[o.format === 'card' ? 'story' : o.format];
    const config = await mp4Config(w, h, o.fps);
    if (!config) throw new Error(t('This PC cannot encode H.264 video here. A GIF still works.'));
    const clip = clipRange();
    const frames = Math.ceil(((clip.end - clip.start) / 1000) * o.fps);
    const body = await encodeMp4({
      config,
      frames,
      fps: o.fps,
      frame: frameMaker(o, w, h, o.fps),
      progress: (p) => status(tf('Making the video… {}%', Math.round(p * 100))),
      cancelled: () => job.cancelled,
    });
    if (!body) return status(t('Cancelled.'));
    status(t('Saving…'));
    await save('mp4', body, startSuffix());
  });
$('save-gif').onclick = () =>
  run(t('Preparing the GIF…'), async (job) => {
    const o = opts();
    const clip = clipRange();
    if (clip.end - clip.start > MAX_GIF_MS + 1400) throw new Error(tf('A GIF can be up to {} seconds: pick fewer lines.', MAX_GIF_MS / 1000));
    const { w, h } = FORMATS[o.format === 'card' ? 'story' : o.format];
    const gw = Math.round(o.gifWidth / 2) * 2;
    const gh = Math.round((h * gw) / w / 2) * 2;
    const frames = Math.ceil(((clip.end - clip.start) / 1000) * o.gifFps);
    const bytes = await encodeGif({
      width: gw,
      height: gh,
      frames,
      fps: o.gifFps,
      frame: frameMaker(o, w, h, o.gifFps, gw, gh),
      progress: (p) => status(tf('Making the GIF… {}%', Math.round(p * 100))),
      cancelled: () => job.cancelled,
    });
    if (!bytes) return status(t('Cancelled.'));
    status(t('Saving…'));
    await save('gif', bytes, startSuffix());
  });
$('cancel').onclick = () => {
  if (busy) busy.cancelled = true;
};

// ---- Wiring ----

function setMode(m) {
  if (!['song', 'lyrics', 'video'].includes(m) || m === mode) return;
  play(false);
  mode = m;
  history.replaceState(null, '', `#${m}`);
  if (m === 'video' && picks.length) {
    // Keep one run: from the first picked line on.
    const first = picks[0];
    picks = [first];
    for (let j = first + 1; j < rows.length && rows[j].endMs - rows[first].ms < 12000; j++) picks.push(j);
    anchor = first;
  } else if (m !== 'song' && !picks.length) pickNow();
  videoTime = clipRange().start;
  changed();
}

for (const b of document.querySelectorAll('.modes button')) b.onclick = () => setMode(b.dataset.mode);
window.addEventListener('share-mode', (e) => setMode(e.detail));
let refreshTimer = 0;
window.addEventListener('share-refresh', () => {
  clearTimeout(refreshTimer);
  refreshTimer = setTimeout(() => load(true), 300);
});
$('clear').onclick = () => {
  picks = [];
  anchor = null;
  changed();
};
$('play').onclick = () => play(!playing);
$('scrub').oninput = () => {
  const clip = clipRange();
  videoTime = clip.start + (Number($('scrub').value) / 1000) * (clip.end - clip.start);
  if (playing) playStart = performance.now() - (videoTime - clip.start);
  else changed();
};
$('follow').onchange = () => {
  follow = $('follow').checked;
  followPlayer();
};
$('preset-save').onclick = () => {
  const name = $('preset-name').value.trim();
  if (!name) return;
  const mp = modePrefs();
  const entry = { name, template: mp.template, user: { ...mp.user }, shared: { ...prefs.shared } };
  const at = prefs.presets.findIndex((p) => p.name === name);
  if (at >= 0) prefs.presets[at] = entry;
  else prefs.presets.push(entry);
  $('preset-name').value = '';
  savePrefs();
  renderPresets();
};
$('reset').onclick = () => {
  modePrefs().user = {};
  restyled();
};
document.addEventListener('visibilitychange', () => {
  if (document.hidden) {
    if (playing) play(false);
  } else followPlayer();
});
document.addEventListener('keydown', (e) => {
  if (e.key === ' ' && mode === 'video' && !['INPUT', 'SELECT', 'BUTTON'].includes(document.activeElement?.tagName)) {
    e.preventDefault();
    play(!playing);
  } else if (e.key === 'Escape' && busy) busy.cancelled = true;
});
new ResizeObserver(() => changed()).observe($('preview-box'));

function renderAll() {
  const tr = data?.track;
  const track = $('track');
  track.replaceChildren();
  if (tr) {
    track.append(el('b', '', tr.title || ''));
    if (tr.artist) track.append(` · ${tr.artist}`);
  }
  videoTime = clipRange().start;
  changed();
}

(async () => {
  // The bundled fonts first, so nothing is laid out with a fallback.
  await Promise.all(
    ['400 20px "ft-sans"', '400 20px "ft-syne"', '400 20px "ft-poster"', '400 20px "ft-serif"', 'italic 400 20px "ft-serif"'].map((f) =>
      document.fonts.load(f).catch(() => {}),
    ),
  );
  await load(false);
  for (const f of data?.fonts || []) addUserFont(f, `ftu-${f}`);
  translatePage();
  changed();
})();
