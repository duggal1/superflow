// pixels.js
const B8 = [
  0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60, 28, 52, 20,
  62, 30, 54, 22, 3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25, 15, 47, 7, 39, 13, 45, 5, 37,
  63, 31, 55, 23, 61, 29, 53, 21,
];
export const bayer = (x, y) => (B8[(y & 7) * 8 + (x & 7)] + 0.5) / 64;
export const RAMP = ' .:-=+*#%@';
const clamp = (v) => (v < 0 ? 0 : v > 1 ? 1 : v);
const LAT = new Float32Array(65536);
for (let i = 0, s = 7; i < 65536; i++) {
  s = (s * 1103515245 + 12345) & 0x7fffffff;
  LAT[i] = ((s >> 8) & 65535) / 65535;
}
export function noise(x, y) {
  // 0..1, smooth, cheap
  const i = Math.floor(x),
    j = Math.floor(y);
  let u = x - i,
    v = y - j;
  u = u * u * (3 - 2 * u);
  v = v * v * (3 - 2 * v);
  const at = (a, b) => LAT[((b & 255) << 8) | (a & 255)],
    a = at(i, j),
    b = at(i + 1, j),
    c = at(i, j + 1);
  return a + (b - a) * u + (c - a) * v + (a - b - c + at(i + 1, j + 1)) * u * v;
}

/** One shared heartbeat: pauses off screen, one still frame under reduced motion. */
function clock(el, fps, draw) {
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  let raf = 0,
    last = 0,
    seen = true,
    on = false;
  const loop = (ms) => {
    if (!on || !seen) {
      raf = 0;
      return;
    }
    raf = requestAnimationFrame(loop);
    if (ms - last >= 1000 / fps - 2) {
      last = ms;
      draw(ms / 1000);
    }
  };
  const wake = () => {
    if (on && seen && !raf) raf = requestAnimationFrame(loop);
  };
  const io = new IntersectionObserver(([e]) => {
    seen = e.isIntersecting;
    wake();
  });
  io.observe(el);
  return {
    show(t = 8) {
      on = false;
      draw(t);
    },
    play() {
      draw(8);
      if (still.matches) return;
      on = true;
      wake();
    },
    destroy() {
      on = false;
      cancelAnimationFrame(raf);
      io.disconnect();
    },
  };
}

/** Dither. Program: (x, y, seconds) → 0..1 along `palette`, or -1 for a clear pixel. */
export function dither(canvas, program, { cols, rows, palette, fps = 12 }) {
  canvas.width = cols;
  canvas.height = rows;
  canvas.style.imageRendering = 'pixelated';
  const ctx = canvas.getContext('2d'),
    img = ctx.createImageData(cols, rows),
    out = new Uint32Array(img.data.buffer);
  const ink = palette.map(
    (h) =>
      ((255 << 24) |
        (parseInt(h.slice(5, 7), 16) << 16) |
        (parseInt(h.slice(3, 5), 16) << 8) |
        parseInt(h.slice(1, 3), 16)) >>>
      0,
  );
  const top = ink.length - 1;
  return clock(canvas, fps, (t) => {
    for (let y = 0, i = 0; y < rows; y++)
      for (let x = 0; x < cols; x++, i++) {
        const v = program(x, y, t);
        if (v < 0) {
          out[i] = 0;
          continue;
        }
        const p = (v > 0.9999 ? 0.9999 : v) * top,
          k = p | 0;
        out[i] = ink[k + (p - k > bayer(x, y) ? 1 : 0)];
      }
    ctx.putImageData(img, 0, 0);
  });
}

/** ASCII. Program: (x, y, seconds) → 0..1 ink density. Renders real text into a <pre>. */
export function ascii(pre, program, { cols, rows, ramp = RAMP, fps = 12 }) {
  const n = ramp.length - 1;
  return clock(pre, fps, (t) => {
    let s = '';
    for (let y = 0; y < rows; y++) {
      for (let x = 0; x < cols; x++) s += ramp[Math.round(clamp(program(x, y, t)) * n)];
      s += '\n';
    }
    pre.textContent = s;
  });
}

/** Any text in any script → coverage grid. `cell` is the width/height of one cell (.6 for mono text, 1 for pixels). */
export function raster(
  text,
  { rows, cell = 1, font = '"Instrument Sans Variable", "Instrument Sans", Inter, sans-serif', weight = 600 },
) {
  const S = 8,
    H = rows * S,
    c = document.createElement('canvas'),
    g = c.getContext('2d', { willReadFrequently: true });
  const set = () => {
    g.font = `${weight} ${H * 0.98}px ${font}`;
    g.letterSpacing = -H * 0.012 + 'px';
    g.textBaseline = 'alphabetic';
  };
  set();
  const cols = Math.ceil(g.measureText(text).width / (S * cell)) + 1,
    cw = S * cell;
  c.width = Math.ceil(cols * cw);
  c.height = H;
  set();
  g.fillText(text, 0, H * 0.76);
  const px = g.getImageData(0, 0, c.width, H).data,
    grid = new Float32Array(cols * rows);
  for (let y = 0; y < rows; y++)
    for (let x = 0; x < cols; x++) {
      let sum = 0,
        k = 0;
      for (let b = y * S; b < (y + 1) * S; b += 2)
        for (let a = Math.floor(x * cw); a < (x + 1) * cw; a += 2) {
          sum += px[(b * c.width + a) * 4 + 3] || 0;
          k++;
        }
      grid[y * cols + x] = sum / k / 255;
    }
  return { cols, rows, at: (x, y) => grid[y * cols + x] || 0 };
}

// ---- programs ----
/** The scene: a sky that runs from palette[0] at the top to the horizon light at the bottom. */
export const sky =
  (cols, rows, sunX = 0.7, sunY = 0.74) =>
  (x, y, t) => {
    const u = x / cols,
      h = y / rows,
      n = noise(x * 0.011 + t * 0.05, y * 0.03 - t * 0.012),
      m = noise(x * 0.034 - t * 0.03, y * 0.085 + 40);
    const dx = ((u - sunX) * cols) / rows,
      d = Math.sqrt(dx * dx + (h - sunY) * (h - sunY));
    const glow = Math.exp(-d * d * 5.5) * 0.42;
    return clamp(h * 0.74 + glow + (n - 0.5) * 0.5 + (m - 0.5) * 0.22 - 0.06);
  };
/** A wave field. level() is 0..1 and is the voice. */
export const sea =
  (cols, rows, level = () => 0) =>
  (x, y, t) => {
    const z = (y + 1) / rows,
      far = 5 / (z + 0.12),
      u = (x - cols / 2) / (0.3 + z * 1.5),
      a = level();
    const w =
      Math.sin(u * 0.13 + far + t * 0.9) +
      Math.sin(u * 0.06 - far * 1.7 + t * 1.3) +
      Math.sin(far * 2.3 + t * 1.7 + Math.sin(u * 0.045 - t * 0.3) * 2);
    return ((w / 3 + 1) / 2) ** (2.8 - 1.6 * a) * (0.3 + 0.8 * z) * (1 + 0.5 * a);
  };
/** A lit drop of liquid. The default empty-state object. `paper` is true when the ink is darker than the glass. */
export const drop =
  (cols, rows, { level = () => 0, paper = () => false } = {}) =>
  (x, y, t) => {
    const X = ((x + 0.5 - cols / 2) / (rows / 2)) * 0.6,
      Y = (y + 0.5 - rows / 2) / (rows / 2),
      a = Math.atan2(Y, X);
    const r =
        0.86 +
        0.035 * Math.sin(a * 3 + t * 1.1) +
        0.04 * Math.sin(a * 2 - t * 0.8) +
        0.12 * level() * Math.sin(a * 5 + t * 4),
      d = Math.hypot(X, Y) / r;
    if (d > 1) return 0;
    const z = Math.sqrt(1 - d * d),
      nx = X / r,
      ny = Y / r;
    const lit =
      Math.max(0, -nx * 0.55 - ny * 0.62 + z * 0.56) ** 1.4 * 0.9 +
      Math.sin(z * 9 - t * 1.6 + nx * 3) * 0.09 +
      (d > 0.92 ? 0.2 : 0);
    return Math.max(0.12, clamp(paper() ? 0.95 - lit : 0.1 + lit));
  };
/** levels: 0..1 per column, newest last. */
export const voice = (levels, rows) => (x, y) => {
  const mid = (rows - 1) / 2,
    off = Math.abs(y - mid) / (mid + 0.5),
    v = levels[x] ?? 0;
  return v > 0.1 && off <= v ? 1 - (off / v) * 0.6 : off < 0.12 ? 0.16 : 0;
};
/** Pixel gradient loader. at() is 0..1, or omit it when the length is unknown. */
export const pour = (cols, at) => (x, y, t) => {
  const c = at
    ? at() * (cols + 14) - x
    : cols * 0.36 -
      Math.abs(((((t * cols * 0.5 - x) % (cols * 1.1)) + cols * 1.1) % (cols * 1.1)) - cols * 0.55);
  if (c / 14 < bayer(x, y)) return -1;
  return 0.5 + 0.5 * Math.sin(x * 0.05 - t * 2.6 + noise(x * 0.08, y * 0.16 + t) * 1.6);
};
/** Fill a stencil (wordmark, icon) with a vertical run of the palette. */
export const stencil =
  (g, live = true) =>
  (x, y, t) =>
    g.at(x, y) < 0.42 ? -1 : clamp((y / g.rows) * 0.95 + (live ? 0.22 * Math.sin(x * 0.06 - t * 1.2) : 0));
