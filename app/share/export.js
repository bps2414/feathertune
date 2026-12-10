// The share window's video encoders, both fed frames drawn one by one (`frame(i)` gives a canvas), so every
// word lands on its own time however slow the machine is. Neither has sound: the app never records or
// re-encodes the page's audio.
// - MP4: WebCodecs' H.264 encoder; the samples go to Rust packed as `share_save` expects (mp4.rs makes the file).
// - GIF: one palette from frames across the clip (median cut), ordered dithering, LZW.
'use strict';

const CODECS = ['avc1.640033', 'avc1.64002A', 'avc1.4D402A', 'avc1.42E02A'];
const yieldNow = () => new Promise((r) => setTimeout(r, 0));

// The first H.264 configuration this machine can encode, or null.
export async function mp4Config(width, height, fps) {
  if (typeof VideoEncoder === 'undefined') return null;
  for (const codec of CODECS) {
    const config = {
      codec,
      width,
      height,
      bitrate: Math.round(width * height * fps * 0.17),
      framerate: fps,
      avc: { format: 'avc' },
      latencyMode: 'quality',
    };
    try {
      const r = await VideoEncoder.isConfigSupported(config);
      if (r.supported) return r.config;
    } catch {
      // Next codec.
    }
  }
  return null;
}

function base64(bytes) {
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

// Gives the packed body (u32 LE length, JSON, samples), or null when cancelled.
export async function encodeMp4({ config, frames, fps, frame, progress, cancelled }) {
  const chunks = [];
  let avcc = null;
  let failure = null;
  const encoder = new VideoEncoder({
    output: (chunk, meta) => {
      const d = meta?.decoderConfig?.description;
      if (d && !avcc) avcc = d instanceof ArrayBuffer ? new Uint8Array(d.slice(0)) : new Uint8Array(d.buffer, d.byteOffset, d.byteLength).slice();
      const data = new Uint8Array(chunk.byteLength);
      chunk.copyTo(data);
      chunks.push({ data, key: chunk.type === 'key' });
    },
    error: (e) => {
      failure = e;
    },
  });
  encoder.configure(config);
  const us = 1e6 / fps;
  try {
    for (let i = 0; i < frames; i++) {
      if (cancelled()) return null;
      if (failure) throw failure;
      const canvas = await frame(i);
      const vf = new VideoFrame(canvas, { timestamp: Math.round(i * us), duration: Math.round(us) });
      encoder.encode(vf, { keyFrame: i % (fps * 2) === 0 });
      vf.close();
      while (encoder.encodeQueueSize > 6) await new Promise((r) => setTimeout(r, 4));
      progress((i + 1) / frames);
      if (i % 3 === 2) await yieldNow();
    }
    await encoder.flush();
  } finally {
    if (encoder.state !== 'closed') encoder.close();
  }
  if (failure) throw failure;
  if (!avcc || !chunks.length) throw new Error('the encoder gave no video');
  const meta = new TextEncoder().encode(
    JSON.stringify({ width: config.width, height: config.height, fps, avcc: base64(avcc), samples: chunks.map((c) => [c.data.length, c.key]) }),
  );
  const total = chunks.reduce((n, c) => n + c.data.length, 0);
  const out = new Uint8Array(4 + meta.length + total);
  new DataView(out.buffer).setUint32(0, meta.length, true);
  out.set(meta, 4);
  let at = 4 + meta.length;
  for (const c of chunks) {
    out.set(c.data, at);
    at += c.data.length;
  }
  return out;
}

// ---- GIF ----

// Up to `n` colors for a histogram of 5-bit-per-channel colors: boxes split at the median of their
// widest channel, the busiest first; each box's weighted average.
function medianCut(hist, n) {
  const bins = [];
  for (let i = 0; i < hist.length; i++) if (hist[i]) bins.push(i);
  const ch = (bin, c) => (bin >> (10 - 5 * c)) & 31;
  const box = (list) => {
    let count = 0;
    const lo = [31, 31, 31];
    const hi = [0, 0, 0];
    for (const b of list) {
      count += hist[b];
      for (let c = 0; c < 3; c++) {
        const v = ch(b, c);
        if (v < lo[c]) lo[c] = v;
        if (v > hi[c]) hi[c] = v;
      }
    }
    const span = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    const axis = span.indexOf(Math.max(...span));
    return { list, count, axis, span: span[axis] };
  };
  const boxes = [box(bins)];
  while (boxes.length < n) {
    let pick = -1;
    let best = 0;
    boxes.forEach((b, i) => {
      const score = b.span > 0 ? b.count * b.span : 0;
      if (score > best) {
        best = score;
        pick = i;
      }
    });
    if (pick < 0) break;
    const b = boxes[pick];
    b.list.sort((x, y) => ch(x, b.axis) - ch(y, b.axis));
    let acc = 0;
    let cut = 1;
    for (let i = 0; i < b.list.length - 1; i++) {
      acc += hist[b.list[i]];
      cut = i + 1;
      if (acc >= b.count / 2) break;
    }
    boxes.splice(pick, 1, box(b.list.slice(0, cut)), box(b.list.slice(cut)));
  }
  return boxes.map((b) => {
    const sum = [0, 0, 0];
    let count = 0;
    for (const bin of b.list) {
      const w = hist[bin];
      count += w;
      for (let c = 0; c < 3; c++) sum[c] += (ch(bin, c) * 8 + 4) * w;
    }
    return sum.map((s) => Math.round(s / Math.max(1, count)));
  });
}

// The nearest palette entry for every 5-bit-per-channel color.
function lookup(palette) {
  const lut = new Uint8Array(32768);
  for (let i = 0; i < 32768; i++) {
    const r = ((i >> 10) & 31) * 8 + 4;
    const g = ((i >> 5) & 31) * 8 + 4;
    const b = (i & 31) * 8 + 4;
    let best = 0;
    let dist = Infinity;
    for (let p = 0; p < palette.length; p++) {
      const c = palette[p];
      const d = (c[0] - r) ** 2 * 3 + (c[1] - g) ** 2 * 4 + (c[2] - b) ** 2 * 2;
      if (d < dist) {
        dist = d;
        best = p;
      }
    }
    lut[i] = best;
  }
  return lut;
}

class Bytes {
  constructor() {
    this.parts = [];
    this.buf = new Uint8Array(1 << 16);
    this.len = 0;
  }
  byte(b) {
    if (this.len === this.buf.length) {
      this.parts.push(this.buf);
      this.buf = new Uint8Array(1 << 16);
      this.len = 0;
    }
    this.buf[this.len++] = b;
  }
  word(w) {
    this.byte(w & 255);
    this.byte((w >> 8) & 255);
  }
  text(s) {
    for (const c of s) this.byte(c.charCodeAt(0));
  }
  done() {
    const all = [...this.parts, this.buf.subarray(0, this.len)];
    const out = new Uint8Array(all.reduce((n, p) => n + p.length, 0));
    let at = 0;
    for (const p of all) {
      out.set(p, at);
      at += p.length;
    }
    return out;
  }
}

const dictCode = new Int16Array(4096 * 256);
const dictStamp = new Int32Array(4096 * 256);
let stamp = 0;

// The GIF LZW of 8-bit indices, as data sub-blocks.
function lzw(indices, out) {
  const min = 8;
  const clear = 1 << min;
  const eoi = clear + 1;
  let size = min + 1;
  let next = eoi + 1;
  let cur = 0;
  let shift = 0;
  const block = new Uint8Array(255);
  let used = 0;
  const flushByte = (b) => {
    block[used++] = b;
    if (used === 255) {
      out.byte(255);
      for (let i = 0; i < 255; i++) out.byte(block[i]);
      used = 0;
    }
  };
  const emit = (code) => {
    cur |= code << shift;
    shift += size;
    while (shift >= 8) {
      flushByte(cur & 255);
      cur >>>= 8;
      shift -= 8;
    }
  };
  out.byte(min);
  stamp++;
  emit(clear);
  let prefix = indices[0];
  for (let i = 1; i < indices.length; i++) {
    const k = indices[i];
    const key = (prefix << 8) | k;
    if (dictStamp[key] === stamp) {
      prefix = dictCode[key];
      continue;
    }
    emit(prefix);
    if (next === 4096) {
      emit(clear);
      next = eoi + 1;
      size = min + 1;
      stamp++;
    } else {
      if (next >= 1 << size) size++;
      dictStamp[key] = stamp;
      dictCode[key] = next++;
    }
    prefix = k;
  }
  emit(prefix);
  emit(eoi);
  if (shift > 0) flushByte(cur & 255);
  if (used) {
    out.byte(used);
    for (let i = 0; i < used; i++) out.byte(block[i]);
  }
  out.byte(0);
}

const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5].map((v) => (v / 16 - 0.47) * 10);

// Gives the GIF's bytes, or null when cancelled. `frame(i)` gives a width × height canvas.
export async function encodeGif({ width, height, frames, fps, frame, progress, cancelled }) {
  const pixels = async (i) => (await frame(i)).getContext('2d', { willReadFrequently: true }).getImageData(0, 0, width, height).data;
  const hist = new Uint32Array(32768);
  const samples = Math.min(12, frames);
  for (let s = 0; s < samples; s++) {
    if (cancelled()) return null;
    const px = await pixels(Math.floor(((s + 0.5) * frames) / samples));
    for (let p = 0; p < px.length; p += 12) hist[((px[p] >> 3) << 10) | ((px[p + 1] >> 3) << 5) | (px[p + 2] >> 3)]++;
    progress((0.1 * (s + 1)) / samples);
  }
  const palette = medianCut(hist, 256);
  while (palette.length < 256) palette.push([0, 0, 0]);
  const lut = lookup(palette);
  const out = new Bytes();
  out.text('GIF89a');
  out.word(width);
  out.word(height);
  out.byte(0xf7);
  out.byte(0);
  out.byte(0);
  for (const [r, g, b] of palette) {
    out.byte(r);
    out.byte(g);
    out.byte(b);
  }
  out.byte(0x21);
  out.byte(0xff);
  out.byte(11);
  out.text('NETSCAPE2.0');
  out.byte(3);
  out.byte(1);
  out.word(0);
  out.byte(0);
  const indices = new Uint8Array(width * height);
  for (let i = 0; i < frames; i++) {
    if (cancelled()) return null;
    const px = await pixels(i);
    for (let y = 0, n = 0; y < height; y++) {
      const row = (y & 3) * 4;
      for (let x = 0; x < width; x++, n++) {
        const d = BAYER[row + (x & 3)];
        const p = n * 4;
        const r = Math.min(255, Math.max(0, px[p] + d)) >> 3;
        const g = Math.min(255, Math.max(0, px[p + 1] + d)) >> 3;
        const b = Math.min(255, Math.max(0, px[p + 2] + d)) >> 3;
        indices[n] = lut[(r << 10) | (g << 5) | b];
      }
    }
    const delay = Math.round(((i + 1) * 100) / fps) - Math.round((i * 100) / fps);
    out.byte(0x21);
    out.byte(0xf9);
    out.byte(4);
    out.byte(0x04);
    out.word(delay);
    out.byte(0);
    out.byte(0);
    out.byte(0x2c);
    out.word(0);
    out.word(0);
    out.word(width);
    out.word(height);
    out.byte(0);
    lzw(indices, out);
    progress(0.1 + (0.9 * (i + 1)) / frames);
    if (i % 2 === 1) await yieldNow();
  }
  out.byte(0x3b);
  return out.done();
}
