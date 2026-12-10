// Share window drawing: `draw` paints one template for a scene, at one moment of the song for a video
// frame (`anim`) or still for a picture. The preview, the PNG, every MP4 frame and every GIF frame come
// from it. Coordinates are the format's own pixels (1080 wide, or 1920 for Wide); the caller scales.
//
// A scene: { track, cover (a square canvas or null), colors, backdrop, lines (the picked ones, each
// { ms, endMs, text, words, translation, gap }), cache (a Map for the canvases made from the cover) }.
// The options are the template's defaults with the user's choices over them (share.js).
'use strict';

export const FORMATS = {
  story: { w: 1080, h: 1920, label: 'Story 9:16' },
  post: { w: 1080, h: 1350, label: 'Post 4:5' },
  square: { w: 1080, h: 1080, label: 'Square 1:1' },
  wide: { w: 1920, h: 1080, label: 'Wide 16:9' },
  card: { w: 1080, h: 0, label: 'Fit the text' },
};

// The bundled fonts (share.css loads them) and a few of Windows'; installed ones are added by share.js.
export const FONTS = [
  { id: 'system', family: 'Segoe UI Variable Display', label: 'Segoe UI' },
  { id: 'ft-sans', family: 'ft-sans', label: 'Plus Jakarta Sans' },
  { id: 'ft-syne', family: 'ft-syne', label: 'Syne' },
  { id: 'ft-poster', family: 'ft-poster', label: 'Anybody' },
  { id: 'ft-serif', family: 'ft-serif', label: 'Instrument Serif' },
  { id: 'georgia', family: 'Georgia', label: 'Georgia' },
  { id: 'mono', family: 'Consolas', label: 'Consolas' },
  { id: 'impact', family: 'Impact', label: 'Impact' },
  { id: 'arial-black', family: 'Arial Black', label: 'Arial Black' },
];
const userFonts = new Map();
export function addUserFont(name, family) {
  userFonts.set('user:' + name, family);
}
export function family(id) {
  return FONTS.find((f) => f.id === id)?.family ?? userFonts.get(id) ?? 'Segoe UI Variable Display';
}

export const DEFAULTS = {
  format: 'story',
  bg: 'auto',
  bgColor: '#1f1b2e',
  gradA: '#6b3bf0',
  gradB: '#f0508a',
  gradAngle: 160,
  font: 'system',
  weight: 700,
  italic: false,
  stretch: 'normal',
  size: 1,
  align: 'left',
  case: 'none',
  leading: 1.18,
  tracking: 0,
  textColor: 'auto',
  showCover: true,
  coverSize: 1,
  coverRadius: 0.08,
  showTitle: true,
  showArtist: true,
  showAlbum: false,
  quote: false,
  bar: false,
  watermark: true,
  translation: 'off',
  grain: 0.12,
  vignette: 0,
  glow: 0,
  shadow: 0,
  duotone: false,
  dither: false,
  halftone: false,
  chroma: false,
  wordStyle: 'karaoke',
  lineStyle: 'slide',
  motion: 'flow',
  pulse: true,
  beat: true,
  fps: 30,
  loop: false,
  gifWidth: 480,
  gifFps: 15,
};

// ---- Colors ----

const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const easeOut = (x) => 1 - Math.pow(1 - clamp(x, 0, 1), 3);
const easeBack = (x) => {
  const c = 1.70158;
  x = clamp(x, 0, 1);
  return 1 + (c + 1) * Math.pow(x - 1, 3) + c * Math.pow(x - 1, 2);
};

export function rgb(h) {
  const n = parseInt(String(h || '#000000').slice(1, 7), 16) || 0;
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}
export function hex(c) {
  return '#' + c.map((v) => clamp(Math.round(v), 0, 255).toString(16).padStart(2, '0')).join('');
}
const rgba = (h, a) => {
  const [r, g, b] = rgb(h);
  return `rgba(${r},${g},${b},${a})`;
};
const lum = (h) => {
  const c = rgb(h).map((v) => {
    v /= 255;
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
};
export const mix = (a, b, t) => {
  const x = rgb(a);
  const y = rgb(b);
  return hex(x.map((v, i) => v + (y[i] - v) * t));
};
function toHsl(h) {
  const [r, g, b] = rgb(h).map((v) => v / 255);
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let hue = max === r ? (g - b) / d + (g < b ? 6 : 0) : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [hue * 60, s, l];
}
function fromHsl(hue, s, l) {
  hue = (((hue % 360) + 360) % 360) / 360;
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  const f = (t) => {
    t = (t + 1) % 1;
    if (t < 1 / 6) return p + (q - p) * 6 * t;
    if (t < 1 / 2) return q;
    if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6;
    return p;
  };
  return hex([f(hue + 1 / 3), f(hue), f(hue - 1 / 3)].map((v) => v * 255));
}
const withLight = (h, l, minS = 0) => {
  const [H, S] = toHsl(h);
  return fromHsl(H, Math.max(S, minS), l);
};
const lightness = (h) => toHsl(h)[2];
// White or near-black, whichever reads better on `bg`.
export const onColor = (bg) => (lum(bg) > 0.24 ? '#141218' : '#ffffff');

function pal(S) {
  const c = S.colors || {};
  const dom = c.dominant?.length ? c.dominant : ['#6b3bf0', '#f0508a', '#22c3d6', '#f5a85c'];
  return {
    accent: c.accent || '#a98bff',
    ink: c.ink || '#120f24',
    onAccent: c.onAccent || '#000000',
    glows: c.glows?.length === 4 ? c.glows : ['#8f6bff', '#ff7aa8', '#5ad6e6', '#ffc27a'],
    dark: c.dark_glows?.length === 4 ? c.dark_glows : ['#6b3bf0', '#c0306a', '#178a99', '#a8642a'],
    dom,
  };
}

// The color most of a background reads as, for the automatic text color.
function backdropTone(S) {
  const b = S.backdrop;
  if (!b) return pal(S).ink;
  if (b.kind === 'flat') return b.color;
  if (b.kind === 'mesh') return mix(b.center, mix(mix(b.corners[0], b.corners[1], 0.5), mix(b.corners[2], b.corners[3], 0.5), 0.5), 0.5);
  return b.stops[1];
}
function bgTone(S, o, kind) {
  switch (kind) {
    case 'solid':
      return o.bgColor;
    case 'gradient':
      return mix(o.gradA, o.gradB, 0.5);
    case 'black':
      return '#000000';
    case 'white':
      return '#ffffff';
    case 'blur':
    case 'field':
    case 'mosaic':
      return S.cover ? mix(pal(S).dom[0], '#000000', 0.4) : pal(S).ink;
    default:
      return backdropTone(S);
  }
}
const textFor = (o, tone) => (o.textColor === 'auto' ? onColor(tone) : o.textColor);

// ---- Canvases made from the cover (kept in the scene) ----

function asset(S, key, make) {
  if (!S.cache.has(key)) S.cache.set(key, make());
  return S.cache.get(key);
}
function canvas(w, h) {
  const c = new OffscreenCanvas(Math.max(1, Math.round(w)), Math.max(1, Math.round(h)));
  return [c, c.getContext('2d')];
}
// A blur filter of `px` in layout pixels: canvas filters ignore the transform, so a scaled preview or a
// smaller GIF would blur relatively more than the full-size picture.
function blurFilter(ctx, px) {
  const t = ctx.getTransform();
  return `blur(${(px * Math.hypot(t.a, t.b)).toFixed(2)}px)`;
}

// The cover, blurred over a W × H area (made at a quarter size, drawn scaled).
function blurred(S, W, H, strength = 1) {
  return asset(S, `blur:${W}x${H}:${strength}`, () => {
    const [c, g] = canvas(W / 4, H / 4);
    g.filter = `blur(${Math.round(14 * strength)}px) saturate(1.35) brightness(${strength > 1 ? 0.9 : 0.78})`;
    const s = Math.max(c.width, c.height) * 1.3;
    g.drawImage(S.cover, (c.width - s) / 2, (c.height - s) / 2, s, s);
    return c;
  });
}
// A soft field of the cover's colors: 5 × 5 cells, blown up and softened.
function field(S, W, H) {
  return asset(S, `field:${W}x${H}`, () => {
    const [small, sg] = canvas(5, 5);
    sg.drawImage(S.cover, 0, 0, 5, 5);
    const [c, g] = canvas(W / 4, H / 4);
    g.filter = 'blur(10px) saturate(1.3)';
    g.imageSmoothingQuality = 'high';
    const s = Math.max(c.width, c.height) * 1.2;
    g.drawImage(small, (c.width - s) / 2, (c.height - s) / 2, s, s);
    return c;
  });
}
function mosaic(S) {
  return asset(S, 'mosaic', () => {
    const [c, g] = canvas(12, 12);
    g.drawImage(S.cover, 0, 0, 12, 12);
    return c;
  });
}
let grainTile = null;
function grain() {
  if (!grainTile) {
    const [c, g] = canvas(160, 160);
    const img = g.createImageData(160, 160);
    for (let i = 0; i < img.data.length; i += 4) {
      const v = Math.random() * 255;
      img.data[i] = img.data[i + 1] = img.data[i + 2] = v;
      img.data[i + 3] = 255;
    }
    g.putImageData(img, 0, 0);
    grainTile = c;
  }
  return grainTile;
}

// ---- Backgrounds ----

function linear(ctx, W, H, angle, stops) {
  const r = (angle * Math.PI) / 180;
  const dx = Math.sin(r);
  const dy = -Math.cos(r);
  const L = (Math.abs(W * dx) + Math.abs(H * dy)) / 2;
  const g = ctx.createLinearGradient(W / 2 - dx * L, H / 2 - dy * L, W / 2 + dx * L, H / 2 + dy * L);
  stops.forEach((c, i) => g.addColorStop(i / (stops.length - 1), c));
  return g;
}

function paintBackdrop(ctx, S, W, H, flow) {
  const b = S.backdrop;
  if (!b) {
    ctx.fillStyle = pal(S).ink;
    ctx.fillRect(0, 0, W, H);
    return;
  }
  if (b.kind === 'flat') {
    ctx.fillStyle = b.color;
    ctx.fillRect(0, 0, W, H);
  } else if (b.kind === 'linear') {
    ctx.fillStyle = linear(ctx, W, H, b.angle + 18 * Math.sin(flow * 0.6), b.stops);
    ctx.fillRect(0, 0, W, H);
  } else if (b.kind === 'radial') {
    const cx = W / 2 + Math.sin(flow * 0.5) * W * 0.06;
    const cy = H / 2 + Math.cos(flow * 0.4) * H * 0.04;
    const g = ctx.createRadialGradient(cx, cy, 0, cx, cy, Math.hypot(W, H) / 2);
    b.stops.forEach((c, i) => g.addColorStop(i / 2, c));
    ctx.fillStyle = g;
    ctx.fillRect(0, 0, W, H);
  } else {
    ctx.fillStyle = b.center;
    ctx.fillRect(0, 0, W, H);
    const spots = [
      [0, 0],
      [W, 0],
      [W, H],
      [0, H],
    ];
    const r = Math.max(W, H) * 0.95;
    spots.forEach(([x, y], i) => {
      const px = x + Math.sin(flow * 0.5 + i * 1.7) * W * 0.08;
      const py = y + Math.cos(flow * 0.45 + i * 2.1) * H * 0.06;
      const g = ctx.createRadialGradient(px, py, 0, px, py, r);
      g.addColorStop(0, b.corners[i]);
      g.addColorStop(1, rgba(b.corners[i], 0));
      ctx.fillStyle = g;
      ctx.fillRect(0, 0, W, H);
    });
  }
}

// Paints the background `kind` (the user's, or the template's own for "auto").
function paintBg(ctx, S, o, W, H, A, kind) {
  const flow = A && o.motion === 'flow' ? A.sec : 0;
  ctx.save();
  if (A) {
    const z = 1 + (o.beat ? 0.022 * A.beat : 0) + (o.motion === 'kenburns' ? 0.14 * A.p : 0);
    if (z !== 1) {
      ctx.translate(W / 2, H / 2);
      ctx.scale(z, z);
      ctx.translate(-W / 2, -H / 2);
    }
  }
  const photo = (make) => {
    if (!S.cover) return paintBackdrop(ctx, S, W, H, flow);
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(make(), 0, 0, W, H);
  };
  switch (kind) {
    case 'solid':
      ctx.fillStyle = o.bgColor;
      ctx.fillRect(0, 0, W, H);
      break;
    case 'gradient':
      ctx.fillStyle = linear(ctx, W, H, o.gradAngle + 20 * Math.sin(flow * 0.6), [o.gradA, o.gradB]);
      ctx.fillRect(0, 0, W, H);
      break;
    case 'black':
    case 'white':
      ctx.fillStyle = kind === 'black' ? '#000' : '#fff';
      ctx.fillRect(0, 0, W, H);
      break;
    case 'blur':
      photo(() => blurred(S, W, H));
      break;
    case 'field':
      photo(() => field(S, W, H));
      break;
    case 'mosaic':
      if (!S.cover) {
        paintBackdrop(ctx, S, W, H, flow);
        break;
      }
      ctx.imageSmoothingEnabled = false;
      {
        const s = Math.max(W, H);
        ctx.drawImage(mosaic(S), (W - s) / 2, (H - s) / 2, s, s);
      }
      ctx.fillStyle = 'rgba(0,0,0,0.25)';
      ctx.fillRect(0, 0, W, H);
      break;
    default:
      paintBackdrop(ctx, S, W, H, flow);
  }
  ctx.restore();
  if (A && o.pulse && A.energy > 0) {
    ctx.save();
    ctx.globalCompositeOperation = 'soft-light';
    ctx.fillStyle = `rgba(255,255,255,${(0.5 * A.energy).toFixed(3)})`;
    ctx.fillRect(0, 0, W, H);
    ctx.restore();
  }
}

// ---- Type ----

const LEAD = 220;
function applyCase(text, c) {
  return c === 'upper' ? text.toLocaleUpperCase() : c === 'lower' ? text.toLocaleLowerCase() : text;
}
function setFont(ctx, o, px, weight = o.weight, italic = o.italic, fam = family(o.font)) {
  ctx.font = `${italic ? 'italic ' : ''}${weight} ${Math.round(px)}px "${fam}", "Segoe UI", sans-serif`;
  ctx.letterSpacing = `${(o.tracking * px).toFixed(2)}px`;
  ctx.fontStretch = fam === 'ft-poster' ? o.stretch : 'normal';
  ctx.textBaseline = 'top';
}
// Words with times: the lyrics' own, else the line's time shared out by length.
function timed(text, start, end) {
  const parts = text.match(/\S+\s*/g) || [text];
  const total = parts.reduce((n, p) => n + p.trim().length, 0) || 1;
  const span = Math.max(300, end - start);
  let at = start;
  return parts.map((p) => {
    const d = (span * p.trim().length) / total;
    const tk = { ms: at, end: at + d, text: p };
    at += d;
    return tk;
  });
}
function tokensOf(line, o) {
  if (o.translation === 'only' && line.translation) return timed(applyCase(line.translation, o.case), line.ms, line.endMs);
  if (line.words?.length) {
    return line.words.map(([ms, text], i, all) => ({
      ms,
      end: i + 1 < all.length ? all[i + 1][0] : Math.max(line.endMs, ms + 200),
      text: applyCase(text, o.case),
    }));
  }
  return timed(applyCase(line.text, o.case), line.ms, line.endMs);
}
// Greedy wrap; a word wider than the line is broken between characters.
function wrap(ctx, tokens, maxW) {
  const rows = [];
  let row = [];
  let x = 0;
  const push = () => {
    if (row.length) {
      const last = row[row.length - 1];
      rows.push({ tokens: row, width: last.x + last.bare });
    }
    row = [];
    x = 0;
  };
  const add = (tk) => {
    const w = ctx.measureText(tk.text).width;
    const bare = ctx.measureText(tk.text.trimEnd()).width;
    if (row.length && x + bare > maxW) push();
    row.push({ ...tk, x, w, bare });
    x += w;
  };
  for (const tk of tokens) {
    if (ctx.measureText(tk.text.trimEnd()).width <= maxW) {
      add(tk);
      continue;
    }
    const chars = [...tk.text];
    const per = (tk.end - tk.ms) / chars.length;
    let piece = '';
    let start = 0;
    chars.forEach((ch, i) => {
      if (piece && ctx.measureText(piece + ch).width > maxW) {
        add({ ms: tk.ms + start * per, end: tk.ms + i * per, text: piece });
        push();
        piece = '';
        start = i;
      }
      piece += ch;
    });
    if (piece) add({ ms: tk.ms + start * per, end: tk.end, text: piece });
  }
  push();
  return rows;
}

// The picked lines laid out at `px` in `maxW`: each line's rows, its translation's, and skip marks.
function layoutLines(ctx, lines, o, maxW, px) {
  const items = [];
  let h = 0;
  const lead = px * o.leading;
  const para = px * 0.34;
  for (const line of lines) {
    if (line.gap && items.length) {
      items.push({ gap: true, y: h, h: px * 0.8 });
      h += px * 0.8;
    }
    setFont(ctx, o, px);
    const it = { line, rows: wrap(ctx, tokensOf(line, o), maxW), px, lead, y: h };
    h += it.rows.length * lead;
    if (o.translation === 'below' && line.translation) {
      const tpx = px * 0.58;
      setFont(ctx, o, tpx, 500, false);
      const rows = wrap(ctx, timed(applyCase(line.translation, o.case), line.ms, line.endMs), maxW);
      it.trans = { rows, px: tpx, lead: tpx * 1.28, y: h + px * 0.14 };
      h += px * 0.14 + rows.length * tpx * 1.28;
    }
    items.push(it);
    h += para;
  }
  if (items.length) h -= para;
  return { items, h, px };
}
// The largest size up to `base` × the user's size at which the lines fit `maxH`.
function fitLines(ctx, lines, o, maxW, maxH, base) {
  let px = base * o.size;
  let L = layoutLines(ctx, lines, o, maxW, px);
  while (L.h > maxH && px > 16) {
    px *= 0.92;
    L = layoutLines(ctx, lines, o, maxW, px);
  }
  return L;
}
const rowX = (x, w, rw, align) => (align === 'center' ? x + (w - rw) / 2 : align === 'right' ? x + w - rw : x);

function textEffects(ctx, o, color, px, photo) {
  if (o.glow > 0) {
    ctx.shadowColor = rgba(color === '#141218' ? '#ffffff' : color, 0.55 + 0.4 * o.glow);
    ctx.shadowBlur = px * 0.6 * o.glow;
  } else if (o.shadow > 0 || photo) {
    ctx.shadowColor = `rgba(0,0,0,${0.25 + 0.4 * (o.shadow || 0.5)})`;
    ctx.shadowBlur = px * 0.22;
    ctx.shadowOffsetY = px * 0.04;
  }
}
function fillToken(ctx, o, text, x, y, px) {
  if (o.chroma) {
    const d = Math.max(2, px * 0.045);
    const fill = ctx.fillStyle;
    ctx.save();
    ctx.globalAlpha *= 0.7;
    ctx.fillStyle = '#ff2a6d';
    ctx.fillText(text, x - d, y);
    ctx.fillStyle = '#05d9e8';
    ctx.fillText(text, x + d, y);
    ctx.restore();
    ctx.fillStyle = fill;
  }
  ctx.fillText(text, x, y);
}
function drawSkip(ctx, x, w, y, align, color) {
  const r = 5;
  const cx = align === 'center' ? x + w / 2 : align === 'right' ? x + w - 3 * r * 3 : x + r * 3;
  ctx.fillStyle = color;
  for (let i = -1; i <= 1; i++) {
    ctx.beginPath();
    ctx.arc(cx + i * r * 3.2, y, r, 0, Math.PI * 2);
    ctx.fill();
  }
}

// A still block of lines.
function drawLines(ctx, L, x, y, w, o, color, accent, photo) {
  ctx.save();
  for (const it of L.items) {
    if (it.gap) {
      drawSkip(ctx, x, w, y + it.y + it.h / 2, o.align, accent);
      continue;
    }
    setFont(ctx, o, it.px);
    ctx.fillStyle = color;
    textEffects(ctx, o, color, it.px, photo);
    it.rows.forEach((r, i) => {
      const rx = rowX(x, w, r.width, o.align);
      const ry = y + it.y + i * it.lead + (it.lead - it.px) / 2;
      for (const tk of r.tokens) fillToken(ctx, o, tk.text, rx + tk.x, ry, it.px);
    });
    if (it.trans) {
      setFont(ctx, o, it.trans.px, 500, false);
      ctx.globalAlpha = 0.72;
      it.trans.rows.forEach((r, i) => {
        ctx.fillText(r.tokens.map((t) => t.text).join(''), rowX(x, w, r.width, o.align), y + it.trans.y + i * it.trans.lead);
      });
      ctx.globalAlpha = 1;
    }
  }
  ctx.restore();
}

// One line at song time `t`, each word as the word style says.
function drawLiveLine(ctx, it, x, y, w, o, color, accent, onAccent, t, alpha, style = o.wordStyle) {
  ctx.save();
  setFont(ctx, o, it.px);
  const lead = it.lead;
  for (let i = 0; i < it.rows.length; i++) {
    const r = it.rows[i];
    const rx = rowX(x, w, r.width, o.align);
    const ry = y + i * lead + (lead - it.px) / 2;
    for (const tk of r.tokens) {
      const tx = rx + tk.x;
      const p = clamp((t - tk.ms) / Math.max(80, tk.end - tk.ms), 0, 1);
      const appear = clamp((t - tk.ms + 110) / 240, 0, 1);
      ctx.fillStyle = color;
      ctx.globalAlpha = alpha;
      ctx.filter = 'none';
      switch (style) {
        case 'karaoke':
          ctx.globalAlpha = alpha * 0.36;
          fillToken(ctx, o, tk.text, tx, ry, it.px);
          if (p > 0) {
            ctx.save();
            ctx.beginPath();
            ctx.rect(tx - it.px * 0.1, ry - lead, tk.bare * p + it.px * 0.1, lead * 3);
            ctx.clip();
            ctx.globalAlpha = alpha;
            textEffects(ctx, o, color, it.px, false);
            fillToken(ctx, o, tk.text, tx, ry, it.px);
            ctx.restore();
          }
          break;
        case 'fade':
          if (appear <= 0) break;
          ctx.globalAlpha = alpha * appear;
          fillToken(ctx, o, tk.text, tx, ry + (1 - easeOut(appear)) * it.px * 0.32, it.px);
          break;
        case 'pop': {
          if (appear <= 0) break;
          const s = easeBack(appear);
          ctx.save();
          ctx.translate(tx + tk.bare / 2, ry + it.px / 2);
          ctx.scale(s, s);
          ctx.globalAlpha = alpha * clamp(appear * 2, 0, 1);
          fillToken(ctx, o, tk.text, -tk.bare / 2, -it.px / 2, it.px);
          ctx.restore();
          break;
        }
        case 'blur':
          if (appear <= 0) break;
          ctx.globalAlpha = alpha * appear;
          if (appear < 1) ctx.filter = blurFilter(ctx, (1 - appear) * it.px * 0.16);
          fillToken(ctx, o, tk.text, tx, ry, it.px);
          ctx.filter = 'none';
          break;
        case 'type': {
          if (t < tk.ms) break;
          const chars = [...tk.text];
          const shown = chars.slice(0, Math.max(1, Math.ceil(p * chars.length))).join('');
          fillToken(ctx, o, shown, tx, ry, it.px);
          break;
        }
        case 'brat':
          if (t < tk.ms - 40) break;
          fillToken(ctx, o, tk.text, tx, ry, it.px);
          break;
        case 'bar': {
          const on = t >= tk.ms && t < tk.end;
          if (on) {
            ctx.fillStyle = accent;
            ctx.beginPath();
            ctx.roundRect(tx - it.px * 0.12, ry - it.px * 0.06, tk.bare + it.px * 0.24, it.px * 1.16, it.px * 0.18);
            ctx.fill();
            ctx.fillStyle = onAccent;
          }
          fillToken(ctx, o, tk.text, tx, ry, it.px);
          break;
        }
        case 'soft': {
          // Sung words bright and lifted a little, the rest dim (the Bloom look).
          const lift = easeOut(clamp((t - tk.ms) / 260, 0, 1));
          ctx.globalAlpha = alpha * (0.38 + 0.62 * p);
          if (o.glow > 0 && p > 0) textEffects(ctx, o, color, it.px, false);
          fillToken(ctx, o, tk.text, tx, ry - lift * it.px * 0.05, it.px);
          ctx.shadowBlur = 0;
          break;
        }
        default:
          fillToken(ctx, o, tk.text, tx, ry, it.px);
      }
    }
  }
  if (it.trans) {
    setFont(ctx, o, it.trans.px, 500, false);
    ctx.fillStyle = color;
    ctx.globalAlpha = alpha * 0.72;
    it.trans.rows.forEach((r, i) => {
      ctx.fillText(r.tokens.map((tk) => tk.text).join(''), rowX(x, w, r.width, o.align), y + (it.trans.y - it.y) + i * it.trans.lead);
    });
  }
  ctx.restore();
}

// The lines of a video in `box`: one at a time, changing as the line style says. The size fits the
// longest line, so it stays the same through the clip.
function drawVideoLines(ctx, S, o, box, color, accent, onAccent, A, photo) {
  if (!S.lines.length) return;
  const key = `vid:${box.w}x${box.h}:${S.sig}`;
  let V = S.cache.get(key);
  if (!V) {
    let px = 84 * o.size;
    let layouts;
    for (;;) {
      layouts = S.lines.map((l) => layoutLines(ctx, [{ ...l, gap: false }], o, box.w, px));
      if (Math.max(...layouts.map((L) => L.h)) <= box.h || px < 18) break;
      px *= 0.92;
    }
    V = { layouts };
    S.cache.set(key, V);
  }
  const t = A.t;
  let k = 0;
  S.lines.forEach((l, i) => {
    if (t >= l.ms - LEAD) k = i;
  });
  const q = clamp((t - (S.lines[k].ms - LEAD)) / 440, 0, 1);
  const place = (i) => {
    const L = V.layouts[i];
    return { it: L.items[0], y: box.y + (box.h - L.h) / 2 };
  };
  ctx.save();
  if (photo) textEffects(ctx, o, color, V.layouts[k].px, true);
  const style = o.lineStyle;
  const shift = V.layouts[k].px * 1.2;
  if (k > 0 && q < 1 && style !== 'cut') {
    const prev = place(k - 1);
    const out = easeOut(q);
    const dy = style === 'slide' ? -shift * out : style === 'push' ? -box.h * 0.5 * out : 0;
    drawLiveLine(ctx, prev.it, box.x, prev.y + dy, box.w, o, color, accent, onAccent, t, 1 - out);
  }
  const cur = place(k);
  const enter = style === 'cut' || k === 0 ? 1 : easeOut(q);
  const dy = style === 'slide' ? shift * (1 - enter) : style === 'push' ? box.h * 0.5 * (1 - enter) : 0;
  drawLiveLine(ctx, cur.it, box.x, cur.y + dy, box.w, o, color, accent, onAccent, t, enter);
  ctx.restore();
}

// ---- Shared pieces ----

function safe(W, H, format) {
  if (format === 'card') return { t: 88, b: 88, l: 88, r: 88 };
  if (H / W > 1.7) return { t: 210, b: 320, l: 80, r: 80 };
  if (W > H) return { t: 84, b: 84, l: 110, r: 110 };
  return { t: 92, b: 92, l: 88, r: 88 };
}
function drawCover(ctx, S, x, y, s, radius, shadow, color = '#ffffff') {
  ctx.save();
  if (shadow) {
    ctx.save();
    ctx.shadowColor = 'rgba(0,0,0,0.45)';
    ctx.shadowBlur = s * 0.12;
    ctx.shadowOffsetY = s * 0.04;
    ctx.fillStyle = '#000';
    ctx.beginPath();
    ctx.roundRect(x, y, s, s, radius);
    ctx.fill();
    ctx.restore();
  }
  ctx.beginPath();
  ctx.roundRect(x, y, s, s, radius);
  ctx.clip();
  if (S.cover) {
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(S.cover, x, y, s, s);
  } else {
    ctx.fillStyle = rgba(color, 0.12);
    ctx.fillRect(x, y, s, s);
    ctx.fillStyle = rgba(color, 0.7);
    ctx.font = `${Math.round(s * 0.42)}px "Segoe UI Symbol", sans-serif`;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText('♪', x + s / 2, y + s / 2);
  }
  ctx.restore();
}
function ellipsis(ctx, text, w) {
  if (ctx.measureText(text).width <= w) return text;
  let lo = 0;
  let hi = text.length;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (ctx.measureText(text.slice(0, mid) + '…').width <= w) lo = mid;
    else hi = mid - 1;
  }
  return text.slice(0, lo).trimEnd() + '…';
}
// Title, artist and album as chosen; gives the height used.
function drawInfo(ctx, S, o, x, y, w, align, color, px, fam = family(o.font)) {
  const rows = [];
  if (o.showTitle && S.track.title) rows.push([applyCase(S.track.title, o.case), Math.max(o.weight, 700), px, 1]);
  if (o.showArtist && S.track.artist) rows.push([applyCase(S.track.artist, o.case), 500, px * 0.78, 0.74]);
  if (o.showAlbum && S.track.album) rows.push([applyCase(S.track.album, o.case), 500, px * 0.66, 0.56]);
  let at = y;
  ctx.save();
  ctx.fillStyle = color;
  for (const [text, weight, size, alpha] of rows) {
    setFont(ctx, { ...o, tracking: 0 }, size, weight, false, fam);
    ctx.globalAlpha = alpha;
    const shown = ellipsis(ctx, text, w);
    ctx.fillText(shown, rowX(x, w, ctx.measureText(shown).width, align), at);
    at += size * 1.28;
  }
  ctx.restore();
  return at - y;
}
const infoHeight = (S, o, px) =>
  (o.showTitle && S.track.title ? px * 1.28 : 0) +
  (o.showArtist && S.track.artist ? px * 0.78 * 1.28 : 0) +
  (o.showAlbum && S.track.album ? px * 0.66 * 1.28 : 0);
function drawMark(ctx, o, x, y, w, align, color, px = 30) {
  if (!o.watermark) return;
  ctx.save();
  ctx.font = `600 ${px}px "Segoe UI Variable Display", "Segoe UI", sans-serif`;
  ctx.letterSpacing = `${px * 0.04}px`;
  ctx.textBaseline = 'top';
  ctx.fillStyle = color;
  ctx.globalAlpha = 0.72;
  const text = 'feathertune';
  ctx.fillText(text, rowX(x, w, ctx.measureText(text).width, align), y);
  ctx.restore();
}

// ---- Post effects (on the canvas' own pixels) ----

function post(ctx, S, o, W, H) {
  const P = pal(S);
  if (o.halftone) {
    const step = 14;
    ctx.save();
    ctx.globalCompositeOperation = 'multiply';
    ctx.fillStyle = 'rgba(0,0,0,0.28)';
    for (let y = 0; y < H; y += step) {
      for (let x = (y / step) % 2 ? step / 2 : 0; x < W; x += step) {
        ctx.beginPath();
        ctx.arc(x, y, step * 0.28, 0, Math.PI * 2);
        ctx.fill();
      }
    }
    ctx.restore();
  }
  if (o.vignette > 0) {
    const g = ctx.createRadialGradient(W / 2, H / 2, Math.min(W, H) * 0.35, W / 2, H / 2, Math.hypot(W, H) / 2);
    g.addColorStop(0, 'rgba(0,0,0,0)');
    g.addColorStop(1, `rgba(0,0,0,${0.7 * o.vignette})`);
    ctx.fillStyle = g;
    ctx.fillRect(0, 0, W, H);
  }
  if (o.duotone || o.dither) {
    const c = ctx.canvas;
    ctx.save();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    const img = ctx.getImageData(0, 0, c.width, c.height);
    const d = img.data;
    const dark = rgb(o.duotone ? withLight(P.dom[0], 0.12, 0.4) : '#000000');
    const light = rgb(o.duotone ? withLight(P.dom[1] || P.accent, 0.82, 0.5) : '#ffffff');
    const ramp = [0, 1 / 3, 2 / 3, 1].map((t) => dark.map((v, i) => v + (light[i] - v) * t));
    const bayer = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    for (let i = 0, n = 0; i < d.length; i += 4, n++) {
      let l = (0.299 * d[i] + 0.587 * d[i + 1] + 0.114 * d[i + 2]) / 255;
      if (o.dither) {
        const x = n % c.width;
        const y = (n / c.width) | 0;
        const step = Math.min(3, Math.floor(l * 3 + bayer[(y & 3) * 4 + (x & 3)] / 16));
        const col = o.duotone ? ramp[step] : ramp[step].map((v, k) => (d[i + k] * 0.15 + v * 0.85));
        d[i] = col[0];
        d[i + 1] = col[1];
        d[i + 2] = col[2];
      } else {
        l = l * l * (3 - 2 * l);
        d[i] = dark[0] + (light[0] - dark[0]) * l;
        d[i + 1] = dark[1] + (light[1] - dark[1]) * l;
        d[i + 2] = dark[2] + (light[2] - dark[2]) * l;
      }
    }
    ctx.putImageData(img, 0, 0);
    ctx.restore();
  }
  if (o.grain > 0) {
    ctx.save();
    ctx.globalCompositeOperation = 'overlay';
    ctx.globalAlpha = 0.45 * o.grain;
    ctx.fillStyle = ctx.createPattern(grain(), 'repeat');
    ctx.fillRect(0, 0, W, H);
    ctx.restore();
  }
}

// ---- Templates ----

// A card's color: the cover's main color, deep enough for white text, vivid enough to be its color.
function cardColor(S, o) {
  if (o.bg === 'solid') return o.bgColor;
  const [, s, l] = toHsl(pal(S).dom[0]);
  return withLight(pal(S).dom[0], clamp(l, 0.3, 0.46), s < 0.08 ? 0 : Math.max(s, 0.38));
}

const templates = [];
const define = (t) => templates.push(t);
export const TEMPLATES = templates;

// Ink, Dark and Paper: the looks the picture card had, with a quote mark and a bar in the accent.
function classic(id, name, bgOf, textOf) {
  const layout = (ctx, S, o, W, H) => {
    const m = safe(W, H, o.format);
    const w = W - m.l - m.r;
    const head = o.showCover || infoHeight(S, o, 40) ? 132 : 0;
    const song = !S.lines.length;
    const big = song ? Math.min(w, (H || W) * 0.5) * o.coverSize : 0;
    const quote = o.quote && !song ? 120 : 0;
    const foot = 64;
    const top = m.t + head + (head ? 56 : 0) + quote;
    return { m, w, head, big, quote, foot, top, song };
  };
  define({
    id,
    name,
    auto: true,
    defaults: { bar: true, quote: true, vignette: id === 'paper' ? 0 : 0.35, grain: 0.14 },
    height(ctx, S, o, W) {
      const g = layout(ctx, S, o, W, 0);
      const L = layoutLines(ctx, S.lines, o, g.w - (o.bar ? 44 : 0), 64 * o.size);
      return Math.round(g.top + (g.song ? g.big + 40 : L.h) + 48 + g.foot + g.m.b);
    },
    draw(ctx, S, o, W, H, A) {
      const P = pal(S);
      if (o.bg === 'auto') bgOf(ctx, S, o, W, H, A, P);
      else paintBg(ctx, S, o, W, H, A, o.bg);
      const tone = o.bg === 'auto' ? (id === 'paper' ? '#f4efe7' : P.ink) : bgTone(S, o, o.bg);
      const color = o.textColor === 'auto' ? textOf(tone) : o.textColor;
      const accent = id === 'paper' ? withLight(P.accent, 0.42, 0.5) : P.accent;
      const g = layout(ctx, S, o, W, H);
      const { m, w } = g;
      let y = m.t;
      if (g.head) {
        const cs = o.showCover ? 132 : 0;
        if (cs) drawCover(ctx, S, m.l, y, cs, cs * o.coverRadius * 2, false, color);
        const ix = m.l + (cs ? cs + 32 : 0);
        const ih = infoHeight(S, o, 40);
        drawInfo(ctx, S, o, ix, y + (cs - ih) / 2, w - (ix - m.l), 'left', color, 40);
        y += g.head + 56;
      }
      if (g.song) {
        const s = Math.min(g.big, H - y - g.foot - m.b - 40);
        drawCover(ctx, S, m.l + (w - s) / 2, y, s, s * o.coverRadius, true, color);
      } else {
        if (g.quote) {
          ctx.save();
          ctx.font = '200px Georgia, serif';
          ctx.textBaseline = 'top';
          ctx.fillStyle = accent;
          ctx.fillText('“', m.l - 8, y - 40);
          ctx.restore();
          y += g.quote;
        }
        const barW = o.bar ? 44 : 0;
        const box = { x: m.l + barW, y, w: w - barW, h: H - y - g.foot - 48 - m.b };
        let barH = box.h;
        if (A) drawVideoLines(ctx, S, o, box, color, accent, P.onAccent, A, false);
        else {
          const L = fitLines(ctx, S.lines, o, box.w, box.h, 64);
          barH = L.h;
          drawLines(ctx, L, box.x, box.y, box.w, o, color, accent, false);
        }
        if (o.bar) {
          const bar = ctx.createLinearGradient(0, box.y, 0, box.y + barH);
          bar.addColorStop(0, accent);
          bar.addColorStop(1, rgba(accent, 0.2));
          ctx.fillStyle = bar;
          ctx.beginPath();
          ctx.roundRect(m.l, box.y + 6, 8, Math.max(20, barH - 12), 4);
          ctx.fill();
        }
      }
      drawMark(ctx, o, m.l, H - m.b - 34, w, 'left', color);
      ctx.save();
      ctx.fillStyle = accent;
      ctx.font = '44px "Segoe UI Symbol", sans-serif';
      ctx.textBaseline = 'top';
      ctx.textAlign = 'right';
      ctx.fillText('♫', W - m.r, H - m.b - 44);
      ctx.restore();
      post(ctx, S, o, W, H);
    },
  });
}

// Card: a rounded card in the cover's color on a deeper shade of it, a small cover and the track on
// top, big bold lines, the mark at the bottom.
define({
  id: 'card',
  name: 'Card',
  auto: true,
  song: true,
  defaults: { weight: 800, font: 'system', grain: 0.06, leading: 1.16 },
  height(ctx, S, o, W) {
    const cw = W - 2 * 72;
    const pad = 64;
    const L = layoutLines(ctx, S.lines, o, cw - 2 * pad, 62 * o.size);
    const body = S.lines.length ? L.h : (cw - 2 * pad) * 0.8 * o.coverSize;
    return Math.round(72 * 2 + pad * 2 + 112 + 52 + body + 64 + 36);
  },
  draw(ctx, S, o, W, H, A) {
    const fill = cardColor(S, o);
    const color = textFor(o, fill);
    const P = pal(S);
    if (['auto', 'solid', 'gradient'].includes(o.bg)) {
      ctx.fillStyle = withLight(fill, Math.max(0.1, lightness(fill) - 0.16), 0);
      ctx.fillRect(0, 0, W, H);
    } else paintBg(ctx, S, o, W, H, A, o.bg);
    const m = o.format === 'card' ? { t: 72, b: 72, l: 72, r: 72 } : safe(W, H, o.format);
    const landscape = W > H;
    const cw = landscape ? Math.min(W - m.l - m.r, H * 1.3) : W - 2 * 72;
    const pad = 64;
    const inner = cw - 2 * pad;
    const avail = H - m.t - m.b;
    const fixed = pad * 2 + 112 + 52 + 64 + 36;
    let body;
    let L = null;
    const song = !S.lines.length;
    if (song) body = Math.min(inner * 0.8 * o.coverSize, avail - fixed);
    else if (A) body = Math.min(avail - fixed, 62 * 1.16 * o.size * 4);
    else {
      L = fitLines(ctx, S.lines, o, inner, avail - fixed, 62);
      body = L.h;
    }
    const ch = fixed + body;
    const cx = (W - cw) / 2;
    const cy = o.format === 'card' ? m.t : m.t + (avail - ch) / 2;
    ctx.save();
    ctx.shadowColor = 'rgba(0,0,0,0.28)';
    ctx.shadowBlur = 60;
    ctx.shadowOffsetY = 18;
    ctx.fillStyle = o.bg === 'gradient' ? linear(ctx, W, H, o.gradAngle, [o.gradA, o.gradB]) : fill;
    ctx.beginPath();
    ctx.roundRect(cx, cy, cw, ch, 40);
    ctx.fill();
    ctx.restore();
    let y = cy + pad;
    if (o.showCover && !song) drawCover(ctx, S, cx + pad, y, 112, 112 * o.coverRadius, false, color);
    const ix = cx + pad + (o.showCover && !song ? 112 + 28 : 0);
    drawInfo(ctx, S, o, ix, y + (112 - infoHeight(S, o, 38)) / 2, cx + cw - pad - ix, 'left', color, 38);
    y += 112 + 52;
    if (song) drawCover(ctx, S, cx + (cw - body) / 2, y, body, body * o.coverRadius, false, color);
    else if (A) drawVideoLines(ctx, S, o, { x: cx + pad, y, w: inner, h: body }, color, color, fill, A, false);
    else drawLines(ctx, L, cx + pad, y, inner, o, color, P.accent, false);
    drawMark(ctx, o, cx + pad, cy + ch - pad - 36, inner, 'left', color, 32);
    post(ctx, S, o, W, H);
  },
});

// Cover: the cover large, its own gradient behind it, the track under it (Song's template).
define({
  id: 'cover',
  name: 'Cover',
  song: true,
  defaults: { align: 'center', weight: 800, coverRadius: 0.035, grain: 0.1, wordStyle: 'fade' },
  draw(ctx, S, o, W, H, A) {
    const kind = o.bg === 'auto' ? 'backdrop' : o.bg;
    paintBg(ctx, S, o, W, H, A, kind);
    const color = textFor(o, bgTone(S, o, kind));
    const P = pal(S);
    const m = safe(W, H, o.format);
    const song = !S.lines.length;
    const photo = ['blur', 'field', 'mosaic'].includes(kind);
    if (W > H) {
      const s = Math.min(H - m.t - m.b, W * 0.42) * Math.min(1, o.coverSize);
      const pulse = A && o.beat ? 1 + 0.012 * A.beat : 1;
      const cx = m.l;
      const cy = (H - s) / 2;
      ctx.save();
      ctx.translate(cx + s / 2, cy + s / 2);
      ctx.scale(pulse, pulse);
      drawCover(ctx, S, -s / 2, -s / 2, s, s * o.coverRadius, true, color);
      ctx.restore();
      const x = cx + s + 90;
      const w = W - m.r - x;
      const ih = infoHeight(S, o, 56);
      const top = song ? (H - ih) / 2 : m.t + 40;
      drawInfo(ctx, S, o, x, top, w, o.align === 'center' ? 'left' : o.align, color, 56);
      if (!song) {
        const box = { x, y: top + ih + 50, w, h: H - m.b - 70 - (top + ih + 50) };
        if (A) drawVideoLines(ctx, S, o, box, color, P.accent, P.onAccent, A, photo);
        else drawLines(ctx, fitLines(ctx, S.lines, o, box.w, box.h, 58), box.x, box.y, box.w, o, color, P.accent, photo);
      }
      drawMark(ctx, o, x, H - m.b - 34, w, 'left', color);
    } else {
      const w = W - m.l - m.r;
      const story = H / W > 1.7;
      const s = (song ? w * (story ? 0.92 : 0.7) : story ? w * 0.74 : w * 0.46) * Math.min(1.1, o.coverSize);
      const ih = infoHeight(S, o, song ? 62 : 52);
      let y = song ? m.t + (H - m.t - m.b - s - 60 - ih - 60) / 2 : m.t + (story ? 20 : 0);
      const pulse = A && o.beat ? 1 + 0.012 * A.beat : 1;
      ctx.save();
      ctx.translate(W / 2, y + s / 2);
      ctx.scale(pulse, pulse);
      drawCover(ctx, S, -s / 2, -s / 2, s, s * o.coverRadius, true, color);
      ctx.restore();
      y += s + (song ? 64 : 48);
      drawInfo(ctx, S, o, m.l, y, w, 'center', color, song ? 62 : 52);
      y += ih + 44;
      if (!song) {
        const box = { x: m.l, y, w, h: H - m.b - 70 - y };
        if (A) drawVideoLines(ctx, S, o, box, color, P.accent, P.onAccent, A, photo);
        else {
          const L = fitLines(ctx, S.lines, o, box.w, box.h, 54);
          drawLines(ctx, L, box.x, box.y + (box.h - L.h) / 2, box.w, o, color, P.accent, photo);
        }
      }
      drawMark(ctx, o, m.l, H - m.b - 34, w, 'center', color);
    }
    post(ctx, S, o, W, H);
  },
});

// Bloom: the cover blurred with two of its lights drifting, huge left-aligned lines; in a video the lines
// scroll up as they are sung, the sung words bright and the rest dim.
define({
  id: 'bloom',
  name: 'Bloom',
  song: true,
  defaults: { bg: 'auto', weight: 800, size: 1, leading: 1.14, grain: 0.08, wordStyle: 'soft', glow: 0.25, coverRadius: 0.05 },
  draw(ctx, S, o, W, H, A) {
    const P = pal(S);
    if (o.bg === 'auto') {
      if (S.cover) {
        ctx.drawImage(blurred(S, W, H, 1.6), 0, 0, W, H);
      } else paintBackdrop(ctx, S, W, H, 0);
      const sec = A ? A.sec : 0;
      const lights = [
        [P.glows[0], 0.25 + 0.12 * Math.sin(sec * 0.31), 0.3 + 0.1 * Math.cos(sec * 0.23)],
        [P.glows[1], 0.75 + 0.1 * Math.cos(sec * 0.27), 0.7 + 0.12 * Math.sin(sec * 0.19)],
      ];
      for (const [c, x, y] of lights) {
        const r = Math.max(W, H) * 0.55;
        const g = ctx.createRadialGradient(x * W, y * H, 0, x * W, y * H, r);
        g.addColorStop(0, rgba(c, 0.42 + (A && o.pulse ? 0.25 * A.energy : 0)));
        g.addColorStop(1, rgba(c, 0));
        ctx.fillStyle = g;
        ctx.fillRect(0, 0, W, H);
      }
      ctx.fillStyle = 'rgba(0,0,0,0.22)';
      ctx.fillRect(0, 0, W, H);
    } else paintBg(ctx, S, o, W, H, A, o.bg);
    const tone = o.bg === 'auto' ? '#202020' : bgTone(S, o, o.bg);
    const color = textFor(o, tone);
    const m = safe(W, H, o.format);
    const w = W - m.l - m.r;
    const song = !S.lines.length;
    let y = m.t;
    if (song) {
      const s = Math.min(w, H - m.t - m.b - 260) * Math.min(1, o.coverSize);
      drawCover(ctx, S, m.l + (w - s) / 2, y + (H - m.t - m.b - s - 220) / 2, s, s * o.coverRadius, true, color);
      drawInfo(ctx, S, o, m.l, y + (H - m.t - m.b - s - 220) / 2 + s + 60, w, 'left', color, 60);
    } else {
      const cs = o.showCover ? 140 : 0;
      if (cs) drawCover(ctx, S, m.l, y, cs, cs * o.coverRadius * 1.6, true, color);
      const ix = m.l + (cs ? cs + 32 : 0);
      drawInfo(ctx, S, o, ix, y + (Math.max(cs, 100) - infoHeight(S, o, 42)) / 2, w - (ix - m.l), 'left', color, 42);
      y += Math.max(cs, infoHeight(S, o, 42)) + 70;
      const box = { x: m.l, y, w, h: H - m.b - 60 - y };
      if (!A) {
        const L = fitLines(ctx, S.lines, o, box.w, box.h, 92);
        drawLines(ctx, L, box.x, box.y, box.w, o, color, P.accent, false);
      } else {
        // The whole run, scrolled so the line sung sits a fifth of the way down.
        const key = `bloom:${box.w}:${S.sig}`;
        let V = S.cache.get(key);
        if (!V) {
          V = layoutLines(ctx, S.lines.map((l) => ({ ...l, gap: false })), o, box.w, 92 * o.size);
          S.cache.set(key, V);
        }
        let k = 0;
        S.lines.forEach((l, i) => {
          if (A.t >= l.ms - LEAD) k = i;
        });
        const at = (i) => V.items[i].y;
        const q = easeOut((A.t - (S.lines[k].ms - LEAD)) / 600);
        const scroll = k > 0 ? at(k - 1) + (at(k) - at(k - 1)) * q : at(0);
        const top = box.y + box.h * 0.18 - scroll;
        ctx.save();
        ctx.beginPath();
        ctx.rect(0, box.y - 20, W, box.h + 40);
        ctx.clip();
        V.items.forEach((it, i) => {
          const yy = top + it.y;
          if (yy > box.y + box.h + 40 || yy + it.rows.length * it.lead < box.y - 40) return;
          const alpha = i === k ? 1 : i < k ? 0.42 : 0.3;
          if (i === k) drawLiveLine(ctx, it, box.x, yy, box.w, o, color, P.accent, P.onAccent, A.t, 1, o.wordStyle);
          else drawLiveLine(ctx, it, box.x, yy, box.w, { ...o, glow: 0 }, color, P.accent, P.onAccent, A.t, alpha, 'none');
        });
        ctx.restore();
      }
    }
    drawMark(ctx, o, m.l, H - m.b - 34, w, 'left', color);
    post(ctx, S, o, W, H);
  },
});

// Vinyl: the cover as a sleeve, the record sliding out of it with the cover as its label; it turns in a video.
define({
  id: 'vinyl',
  name: 'Vinyl',
  song: true,
  defaults: { bg: 'auto', weight: 700, grain: 0.14, vignette: 0.3, coverRadius: 0.01 },
  draw(ctx, S, o, W, H, A) {
    const kind = o.bg === 'auto' ? 'field' : o.bg;
    paintBg(ctx, S, o, W, H, A, kind);
    if (o.bg === 'auto') {
      ctx.fillStyle = 'rgba(0,0,0,0.35)';
      ctx.fillRect(0, 0, W, H);
    }
    const color = textFor(o, o.bg === 'auto' ? '#202020' : bgTone(S, o, kind));
    const P = pal(S);
    const m = safe(W, H, o.format);
    const landscape = W > H;
    const s = (landscape ? H * 0.62 : Math.min(W * 0.6, H * 0.36)) * Math.min(1.15, o.coverSize);
    const sx = landscape ? m.l : m.l;
    const sy = landscape ? (H - s) / 2 : m.t + 20;
    const d = s * 0.96;
    const dx = sx + s * 0.58 + d / 2;
    const dy = sy + s / 2;
    const turn = A && o.motion !== 'none' ? (A.t / 1000) * 3.4 : 0.4;
    // The record.
    ctx.save();
    ctx.translate(dx, dy);
    ctx.rotate(turn);
    ctx.shadowColor = 'rgba(0,0,0,0.5)';
    ctx.shadowBlur = 40;
    ctx.fillStyle = '#0c0c0e';
    ctx.beginPath();
    ctx.arc(0, 0, d / 2, 0, Math.PI * 2);
    ctx.fill();
    ctx.shadowBlur = 0;
    ctx.strokeStyle = 'rgba(255,255,255,0.045)';
    ctx.lineWidth = 1.5;
    for (let r = d * 0.2; r < d / 2 - 6; r += 7) {
      ctx.beginPath();
      ctx.arc(0, 0, r, 0, Math.PI * 2);
      ctx.stroke();
    }
    const shine = ctx.createLinearGradient(-d / 2, -d / 2, d / 2, d / 2);
    shine.addColorStop(0.35, 'rgba(255,255,255,0)');
    shine.addColorStop(0.5, 'rgba(255,255,255,0.08)');
    shine.addColorStop(0.65, 'rgba(255,255,255,0)');
    ctx.fillStyle = shine;
    ctx.beginPath();
    ctx.arc(0, 0, d / 2, 0, Math.PI * 2);
    ctx.fill();
    const label = d * 0.34;
    ctx.save();
    ctx.beginPath();
    ctx.arc(0, 0, label / 2, 0, Math.PI * 2);
    ctx.clip();
    if (S.cover) ctx.drawImage(S.cover, -label / 2, -label / 2, label, label);
    else {
      ctx.fillStyle = P.accent;
      ctx.fillRect(-label / 2, -label / 2, label, label);
    }
    ctx.restore();
    ctx.fillStyle = '#0c0c0e';
    ctx.beginPath();
    ctx.arc(0, 0, d * 0.016, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
    // The sleeve.
    drawCover(ctx, S, sx, sy, s, s * o.coverRadius, true, color);
    const w = W - m.l - m.r;
    if (landscape) {
      const x = dx + d / 2 + 70;
      const tw = W - m.r - x;
      const ih = infoHeight(S, o, 50);
      drawInfo(ctx, S, o, x, m.t + 30, tw, 'left', color, 50);
      if (S.lines.length) {
        const box = { x, y: m.t + 30 + ih + 40, w: tw, h: H - m.b - 70 - (m.t + 30 + ih + 40) };
        if (A) drawVideoLines(ctx, S, o, box, color, P.accent, P.onAccent, A, true);
        else drawLines(ctx, fitLines(ctx, S.lines, o, box.w, box.h, 52), box.x, box.y, box.w, o, color, P.accent, true);
      }
      drawMark(ctx, o, x, H - m.b - 34, tw, 'left', color);
    } else {
      let y = sy + s + 70;
      drawInfo(ctx, S, o, m.l, y, w, o.align, color, 54);
      y += infoHeight(S, o, 54) + 44;
      if (S.lines.length) {
        const box = { x: m.l, y, w, h: H - m.b - 70 - y };
        if (A) drawVideoLines(ctx, S, o, box, color, P.accent, P.onAccent, A, true);
        else drawLines(ctx, fitLines(ctx, S.lines, o, box.w, box.h, 58), box.x, box.y, box.w, o, color, P.accent, true);
      }
      drawMark(ctx, o, m.l, H - m.b - 34, w, o.align, color);
    }
    post(ctx, S, o, W, H);
  },
});

// Polaroid: the cover as an instant photo, tilted, the lines written under it.
define({
  id: 'polaroid',
  name: 'Polaroid',
  song: true,
  defaults: { bg: 'auto', font: 'ft-serif', italic: true, weight: 400, size: 1.1, leading: 1.1, grain: 0.18, align: 'center', wordStyle: 'type' },
  draw(ctx, S, o, W, H, A) {
    const kind = o.bg === 'auto' ? 'blur' : o.bg;
    paintBg(ctx, S, o, W, H, A, kind);
    const color = textFor(o, bgTone(S, o, kind));
    const P = pal(S);
    const m = safe(W, H, o.format);
    const landscape = W > H;
    const fw = (landscape ? H * 0.62 : Math.min(W * 0.74, H * 0.4)) * Math.min(1.15, o.coverSize);
    const fh = fw * 1.2;
    const fx = landscape ? m.l + 40 : (W - fw) / 2;
    const fy = landscape ? (H - fh) / 2 : m.t + 10;
    const tilt = (-3 * Math.PI) / 180 + (A && o.motion !== 'none' ? Math.sin(A.sec * 0.8) * 0.01 : 0);
    ctx.save();
    ctx.translate(fx + fw / 2, fy + fh / 2);
    ctx.rotate(tilt);
    ctx.shadowColor = 'rgba(0,0,0,0.4)';
    ctx.shadowBlur = 50;
    ctx.shadowOffsetY = 20;
    ctx.fillStyle = '#fbfaf6';
    ctx.fillRect(-fw / 2, -fh / 2, fw, fh);
    ctx.shadowColor = 'transparent';
    const pad = fw * 0.06;
    const ps = fw - 2 * pad;
    if (S.cover) ctx.drawImage(S.cover, -fw / 2 + pad, -fh / 2 + pad, ps, ps);
    else {
      ctx.fillStyle = P.accent;
      ctx.fillRect(-fw / 2 + pad, -fh / 2 + pad, ps, ps);
    }
    // The title in pen on the strip.
    setFont(ctx, { ...o, tracking: 0 }, fw * 0.07, o.weight, true);
    ctx.fillStyle = '#25222a';
    ctx.textAlign = 'center';
    const cap = ellipsis(ctx, S.track.title || '', ps);
    ctx.fillText(cap, 0, -fh / 2 + pad + ps + (fh - pad - ps - fw * 0.07) / 2);
    ctx.restore();
    const lx = landscape ? fx + fw + 90 : m.l;
    const lw = landscape ? W - m.r - lx : W - m.l - m.r;
    let y = landscape ? m.t + 40 : fy + fh + 70;
    if (o.showArtist && S.track.artist) {
      setFont(ctx, { ...o, tracking: 0.02 }, 36, 500, false, 'Segoe UI Variable Display');
      ctx.fillStyle = color;
      ctx.globalAlpha = 0.8;
      const a = ellipsis(ctx, applyCase(S.track.artist, o.case), lw);
      ctx.fillText(a, rowX(lx, lw, ctx.measureText(a).width, landscape ? 'left' : o.align), y);
      ctx.globalAlpha = 1;
      y += 70;
    }
    if (S.lines.length) {
      const box = { x: lx, y, w: lw, h: H - m.b - 70 - y };
      const oo = landscape ? { ...o, align: 'left' } : o;
      if (A) drawVideoLines(ctx, S, oo, box, color, P.accent, P.onAccent, A, true);
      else drawLines(ctx, fitLines(ctx, S.lines, oo, box.w, box.h, 66), box.x, box.y, box.w, oo, color, P.accent, true);
    }
    drawMark(ctx, o, lx, H - m.b - 34, lw, landscape ? 'left' : o.align, color);
    post(ctx, S, o, W, H);
  },
});

// Editorial: a magazine page: paper, huge serif lines, the cover as a small stamp, thin rules.
define({
  id: 'editorial',
  name: 'Editorial',
  song: true,
  defaults: { bg: 'auto', font: 'ft-serif', weight: 400, size: 1.15, leading: 1.04, grain: 0.1, coverRadius: 0, wordStyle: 'fade' },
  draw(ctx, S, o, W, H, A) {
    const paper = '#f2ede3';
    if (o.bg === 'auto') {
      ctx.fillStyle = paper;
      ctx.fillRect(0, 0, W, H);
    } else paintBg(ctx, S, o, W, H, A, o.bg);
    const color = textFor(o, o.bg === 'auto' ? paper : bgTone(S, o, o.bg));
    const P = pal(S);
    const m = safe(W, H, o.format);
    const w = W - m.l - m.r;
    const mono = 'Consolas';
    const rule = (y) => {
      ctx.fillStyle = color;
      ctx.globalAlpha = 0.85;
      ctx.fillRect(m.l, y, w, 2);
      ctx.globalAlpha = 1;
    };
    rule(m.t);
    setFont(ctx, { ...o, tracking: 0.12 }, 24, 400, false, mono);
    ctx.fillStyle = color;
    const meta = `Nº ${String((S.track.title || '').length % 90 + 1).padStart(2, '0')} — ${(S.track.artist || '').toUpperCase()}`;
    ctx.fillText(ellipsis(ctx, meta, w - 220), m.l, m.t + 22);
    const stamp = o.showCover ? 170 * Math.min(1.4, o.coverSize) : 0;
    if (stamp) drawCover(ctx, S, W - m.r - stamp, m.t + 22, stamp, stamp * o.coverRadius, false, color);
    let y = m.t + 22 + Math.max(stamp, 40) + 60;
    const song = !S.lines.length;
    const bottom = H - m.b - 120;
    if (song) {
      setFont(ctx, o, 150 * o.size);
      const L = fitLines(ctx, [{ ms: 0, endMs: 1, text: S.track.title || '', words: [] }], { ...o, translation: 'off' }, w, bottom - y, 170);
      drawLines(ctx, L, m.l, y, w, o, color, P.accent, false);
    } else {
      const box = { x: m.l, y, w, h: bottom - y };
      if (A) drawVideoLines(ctx, S, o, box, color, withLight(P.accent, 0.4, 0.5), '#ffffff', A, false);
      else drawLines(ctx, fitLines(ctx, S.lines, o, w, box.h, 118), m.l, y, w, o, color, withLight(P.accent, 0.4, 0.5), false);
    }
    rule(H - m.b - 90);
    setFont(ctx, { ...o, tracking: 0.1 }, 24, 400, false, mono);
    ctx.fillStyle = color;
    const foot = [o.showTitle ? S.track.title : '', o.showAlbum ? S.track.album : ''].filter(Boolean).join(' — ').toUpperCase();
    ctx.fillText(ellipsis(ctx, foot, w - 260), m.l, H - m.b - 66);
    if (o.watermark) {
      ctx.globalAlpha = 0.7;
      const mark = 'FEATHERTUNE';
      ctx.fillText(mark, W - m.r - ctx.measureText(mark).width, H - m.b - 66);
      ctx.globalAlpha = 1;
    }
    post(ctx, S, o, W, H);
  },
});

// Receipt: a till receipt of the track, the lines as its items.
function hash(text) {
  let h = 2166136261;
  for (const ch of text) h = Math.imul(h ^ ch.codePointAt(0), 16777619) >>> 0;
  return h;
}
const clock = (ms) => {
  const s = Math.max(0, Math.round(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
};
define({
  id: 'receipt',
  name: 'Receipt',
  song: true,
  defaults: { bg: 'auto', font: 'mono', weight: 400, case: 'upper', size: 0.9, leading: 1.25, grain: 0.12, wordStyle: 'type', lineStyle: 'cut' },
  draw(ctx, S, o, W, H, A) {
    const kind = o.bg === 'auto' ? 'blur' : o.bg;
    paintBg(ctx, S, o, W, H, A, kind);
    const m = safe(W, H, o.format);
    const pw = Math.min(W * 0.76, 820, (H - m.t - m.b) * 0.9);
    const px0 = (W - pw) / 2;
    const ink = '#1d1b1f';
    const fs = 30;
    const pad = 54;
    const inner = pw - 2 * pad;
    const items = [];
    const center = (text, size = fs, weight = 400) => items.push({ text, size, weight, align: 'center' });
    const pair = (a, b) => items.push({ pair: [a, b] });
    const dash = () => items.push({ dash: true });
    center(o.watermark ? 'FEATHERTUNE' : '♪', 44, 700);
    center(new Date().toLocaleString(undefined, { dateStyle: 'short', timeStyle: 'short' }));
    dash();
    const label = (k) => applyCase(S.labels?.[k] || k, 'upper');
    if (o.showTitle) pair(label('track'), applyCase(S.track.title || '', o.case));
    if (o.showArtist) pair(label('artist'), applyCase(S.track.artist || '', o.case));
    if (o.showAlbum && S.track.album) pair(label('album'), applyCase(S.track.album, o.case));
    dash();
    const listTop = items.length;
    const song = !S.lines.length;
    if (!song && !A) for (const l of S.lines) items.push({ line: l });
    // Measure.
    setFont(ctx, o, fs);
    const rowsOf = (it) => {
      if (it.dash) return fs * 1.2;
      if (it.pair) return fs * 1.35;
      if (it.line) {
        setFont(ctx, o, fs * o.size);
        it.rows = wrap(ctx, tokensOf(it.line, o), inner - 120);
        it.trans = o.translation === 'below' && it.line.translation ? wrap(ctx, timed(applyCase(it.line.translation, o.case), 0, 1), inner - 120) : [];
        return (it.rows.length + it.trans.length) * fs * o.size * o.leading + fs * 0.4;
      }
      return it.size * 1.35;
    };
    let body = items.reduce((n, it) => n + rowsOf(it), 0);
    const videoH = A && !song ? Math.min(H * 0.32, fs * 6) : 0;
    const coverH = song && o.showCover ? inner * 0.7 : 0;
    const tail = fs * 1.2 + fs * 1.35 * 2 + fs * 1.2 + 110 + fs * 1.6;
    let ph = pad * 2 + body + videoH + coverH + tail;
    const maxH = H - m.t - m.b;
    const scale = ph > maxH ? maxH / ph : 1;
    ctx.save();
    ctx.translate(W / 2, m.t + (maxH - ph * scale) / 2);
    ctx.scale(scale, scale);
    ctx.translate(-W / 2, 0);
    // Paper with torn edges.
    ctx.save();
    ctx.shadowColor = 'rgba(0,0,0,0.35)';
    ctx.shadowBlur = 40;
    ctx.shadowOffsetY = 14;
    ctx.fillStyle = '#fbfaf7';
    ctx.beginPath();
    const tooth = 18;
    ctx.moveTo(px0, 0);
    for (let x = px0; x < px0 + pw; x += tooth) ctx.lineTo(x + tooth / 2, tooth * 0.6), ctx.lineTo(Math.min(x + tooth, px0 + pw), 0);
    ctx.lineTo(px0 + pw, ph);
    for (let x = px0 + pw; x > px0; x -= tooth) ctx.lineTo(x - tooth / 2, ph - tooth * 0.6), ctx.lineTo(Math.max(x - tooth, px0), ph);
    ctx.closePath();
    ctx.fill();
    ctx.restore();
    let y = pad;
    const x = px0 + pad;
    ctx.fillStyle = ink;
    items.forEach((it, i) => {
      if (i === listTop && coverH) {
        ctx.save();
        ctx.filter = 'grayscale(1) contrast(1.2)';
        drawCover(ctx, S, x + (inner - coverH) / 2, y, coverH, 0, false, ink);
        ctx.restore();
        y += coverH + fs;
      }
      if (it.dash) {
        setFont(ctx, { ...o, tracking: 0 }, fs, 400, false, 'Consolas');
        ctx.fillText('-'.repeat(Math.floor(inner / ctx.measureText('-').width)), x, y);
        y += fs * 1.2;
      } else if (it.pair) {
        setFont(ctx, { ...o, tracking: 0 }, fs, 400, false, 'Consolas');
        ctx.fillText(it.pair[0], x, y);
        const v = ellipsis(ctx, it.pair[1], inner - 180);
        ctx.fillText(v, x + inner - ctx.measureText(v).width, y);
        y += fs * 1.35;
      } else if (it.line) {
        setFont(ctx, o, fs * o.size);
        const lead = fs * o.size * o.leading;
        it.rows.forEach((r, k) => ctx.fillText(r.tokens.map((t) => t.text).join(''), x, y + k * lead));
        ctx.globalAlpha = 0.6;
        it.trans.forEach((r, k) => ctx.fillText(r.tokens.map((t) => t.text).join(''), x, y + (it.rows.length + k) * lead));
        ctx.globalAlpha = 1;
        setFont(ctx, { ...o, tracking: 0 }, fs, 400, false, 'Consolas');
        const tm = clock(it.line.ms);
        ctx.fillText(tm, x + inner - ctx.measureText(tm).width, y);
        y += (it.rows.length + it.trans.length) * lead + fs * 0.4;
      } else {
        setFont(ctx, { ...o, tracking: 0.1 }, it.size, it.weight, false, 'Consolas');
        const tw = ctx.measureText(it.text).width;
        ctx.fillText(it.text, x + (inner - tw) / 2, y);
        y += it.size * 1.35;
      }
    });
    if (videoH) {
      drawVideoLines(ctx, S, { ...o, align: 'left' }, { x, y, w: inner, h: videoH }, ink, ink, '#fbfaf7', A, false);
      y += videoH;
    }
    setFont(ctx, { ...o, tracking: 0 }, fs, 400, false, 'Consolas');
    ctx.fillText('-'.repeat(Math.floor(inner / ctx.measureText('-').width)), x, y);
    y += fs * 1.2;
    const total = S.lines.length ? `${S.lines.length}` : '1';
    ctx.fillText(label('items'), x, y);
    ctx.fillText(total, x + inner - ctx.measureText(total).width, y);
    y += fs * 1.35;
    const len = clock((S.track.duration || 0) * 1000);
    ctx.fillText(label('length'), x, y);
    ctx.fillText(len, x + inner - ctx.measureText(len).width, y);
    y += fs * 1.35 + fs * 1.2;
    // A barcode from the title.
    let h = hash(`${S.track.title}\n${S.track.artist}`);
    let bx = x + inner * 0.1;
    while (bx < x + inner * 0.9) {
      h = Math.imul(h ^ (h >>> 15), 2246822507) >>> 0;
      const bw = 2 + (h % 4) * 2;
      if ((h >>> 8) % 3) ctx.fillRect(bx, y, bw, 90);
      bx += bw + 2 + ((h >>> 4) % 3) * 2;
    }
    y += 110;
    setFont(ctx, { ...o, tracking: 0.08 }, 24, 400, false, 'Consolas');
    const thanks = label('thanks');
    ctx.fillText(thanks, x + (inner - ctx.measureText(thanks).width) / 2, y);
    ctx.restore();
    post(ctx, S, o, W, H);
  },
});

// Glass: the cover blurred full bleed, a frosted panel with the cover, the track and the lines.
define({
  id: 'glass',
  name: 'Glass',
  song: true,
  defaults: { bg: 'auto', weight: 700, grain: 0.1, coverRadius: 0.06, shadow: 0.3 },
  draw(ctx, S, o, W, H, A) {
    const kind = o.bg === 'auto' ? 'blur' : o.bg;
    paintBg(ctx, S, o, W, H, A, kind);
    const P = pal(S);
    const m = safe(W, H, o.format);
    const pw = W - m.l - m.r + 40;
    const px = (W - pw) / 2;
    const ph = H - m.t - m.b + 40;
    const py = m.t - 20;
    ctx.save();
    ctx.beginPath();
    ctx.roundRect(px, py, pw, ph, 48);
    ctx.clip();
    if (S.cover) ctx.drawImage(blurred(S, W, H, 2.2), 0, 0, W, H);
    ctx.fillStyle = 'rgba(255,255,255,0.10)';
    ctx.fillRect(px, py, pw, ph);
    ctx.restore();
    ctx.save();
    ctx.strokeStyle = 'rgba(255,255,255,0.28)';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.roundRect(px + 1, py + 1, pw - 2, ph - 2, 48);
    ctx.stroke();
    ctx.restore();
    const color = o.textColor === 'auto' ? '#ffffff' : o.textColor;
    const pad = 56;
    const x = px + pad;
    const w = pw - 2 * pad;
    let y = py + pad;
    const song = !S.lines.length;
    const s = (song ? Math.min(w, ph - 2 * pad - 220) : Math.min(w * 0.5, ph * 0.3)) * Math.min(1.2, o.coverSize);
    if (o.showCover || song) drawCover(ctx, S, x + (w - s) / 2, y, s, s * o.coverRadius, true, color);
    y += s + 50;
    drawInfo(ctx, S, o, x, y, w, 'center', color, song ? 60 : 48);
    y += infoHeight(S, o, song ? 60 : 48) + 40;
    if (!song) {
      const box = { x, y, w, h: py + ph - pad - 60 - y };
      if (A) drawVideoLines(ctx, S, { ...o, align: o.align === 'left' ? 'center' : o.align }, box, color, P.accent, P.onAccent, A, true);
      else {
        const oo = { ...o, align: o.align === 'left' ? 'center' : o.align };
        const L = fitLines(ctx, S.lines, oo, w, box.h, 54);
        drawLines(ctx, L, x, y + (box.h - L.h) / 2, w, oo, color, P.accent, true);
      }
    }
    drawMark(ctx, o, x, py + ph - pad - 30, w, 'center', color, 28);
    post(ctx, S, o, W, H);
  },
});

// Brat: a flat field of color, narrow blurred lowercase words in the middle.
define({
  id: 'brat',
  name: 'Brat',
  song: true,
  defaults: { bg: 'auto', font: 'ft-poster', stretch: 'ultra-condensed', weight: 500, case: 'lower', align: 'center', showCover: false, showArtist: false, showTitle: false, grain: 0.05, leading: 1.02, wordStyle: 'brat', lineStyle: 'cut', size: 1.2 },
  draw(ctx, S, o, W, H, A) {
    const P = pal(S);
    let fill;
    if (o.bg === 'auto') {
      fill = withLight(P.dom[0], 0.62, 0.55);
      ctx.fillStyle = fill;
      ctx.fillRect(0, 0, W, H);
    } else {
      paintBg(ctx, S, o, W, H, A, o.bg);
      fill = bgTone(S, o, o.bg);
    }
    const color = o.textColor === 'auto' ? (lum(fill) > 0.24 ? '#000000' : '#ffffff') : o.textColor;
    const m = safe(W, H, o.format);
    const w = W - m.l - m.r;
    const lines = S.lines.length ? S.lines : [{ ms: 0, endMs: 1, text: S.track.title || '', words: [] }];
    const box = { x: m.l, y: m.t + 40, w, h: H - m.t - m.b - 120 };
    ctx.save();
    ctx.filter = blurFilter(ctx, 1.6);
    if (A && S.lines.length) drawVideoLines(ctx, { ...S, lines }, o, box, color, color, fill, A, false);
    else {
      const L = fitLines(ctx, lines, o, w, box.h, 150);
      drawLines(ctx, L, box.x, box.y + (box.h - L.h) / 2, w, o, color, color, false);
    }
    ctx.restore();
    if (o.showTitle || o.showArtist) drawInfo(ctx, S, o, m.l, H - m.b - 110, w, 'center', color, 34);
    drawMark(ctx, o, m.l, H - m.b - 34, w, 'center', color, 26);
    post(ctx, S, o, W, H);
  },
});

classic(
  'ink',
  'Ink',
  (ctx, S, o, W, H, A, P) => {
    ctx.fillStyle = P.ink;
    ctx.fillRect(0, 0, W, H);
    const sec = A && o.motion === 'flow' ? A.sec : 0;
    const spots = [
      [0.15, 0.1, 0.75],
      [0.95, 0.35, 0.6],
      [0.1, 0.8, 0.65],
      [0.85, 0.95, 0.55],
    ];
    spots.forEach(([x, y, r], i) => {
      const cx = (x + 0.05 * Math.sin(sec * 0.4 + i)) * W;
      const cy = (y + 0.04 * Math.cos(sec * 0.35 + i * 2)) * H;
      const g = ctx.createRadialGradient(cx, cy, 0, cx, cy, r * Math.max(W, H));
      g.addColorStop(0, rgba(P.dark[i], 0.55 + (A && o.pulse ? 0.3 * A.energy : 0)));
      g.addColorStop(1, rgba(P.dark[i], 0));
      ctx.fillStyle = g;
      ctx.fillRect(0, 0, W, H);
    });
  },
  () => '#ffffff',
);
classic(
  'dark',
  'Dark',
  (ctx, S, o, W, H) => {
    ctx.fillStyle = '#101014';
    ctx.fillRect(0, 0, W, H);
  },
  () => '#ffffff',
);
classic(
  'paper',
  'Paper',
  (ctx, S, o, W, H, A, P) => {
    ctx.fillStyle = '#f4efe7';
    ctx.fillRect(0, 0, W, H);
    P.glows.forEach((c, i) => {
      const x = [0.1, 0.9, 0.2, 0.85][i] * W;
      const y = [0.05, 0.3, 0.85, 0.95][i] * H;
      const g = ctx.createRadialGradient(x, y, 0, x, y, Math.max(W, H) * 0.6);
      g.addColorStop(0, rgba(c, 0.22));
      g.addColorStop(1, rgba(c, 0));
      ctx.fillStyle = g;
      ctx.fillRect(0, 0, W, H);
    });
  },
  () => '#1b1720',
);

export const template = (id) => templates.find((t) => t.id === id) || templates[0];

// The picture's size for `o.format` (Fit the text: the template's own height, when it has one).
export function size(ctx, S, o) {
  const f = FORMATS[o.format] || FORMATS.story;
  const t = template(o.template);
  if (o.format === 'card') {
    if (!t.auto) return { w: FORMATS.post.w, h: FORMATS.post.h };
    return { w: f.w, h: Math.max(600, Math.min(4000, t.height(ctx, S, o, f.w))) };
  }
  return { w: f.w, h: f.h };
}

// Draws the template in W × H; `anim` is null for a picture, else { t, sec, p, energy, beat }.
export function draw(ctx, S, o, W, H, anim = null) {
  const t = template(o.template);
  ctx.save();
  ctx.textAlign = 'left';
  ctx.textBaseline = 'top';
  t.draw(ctx, S, { ...o, format: o.format === 'card' && !t.auto ? 'post' : o.format }, W, H, anim);
  ctx.restore();
}
