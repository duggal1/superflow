// ASCII identity field. A slow domain-warped flow rendered as a glyph ramp, with
// the pixel panda standing in it. Glyphs are our own 5x7 bitmaps (no font
// dependency, always on the pixel grid). The backing store is one canvas pixel
// per CSS pixel, upscaled with `image-rendering: pixelated`, so every glyph
// pixel is an exact 2x2 block on Retina. Only cells whose glyph or tint changed
// are rewritten; the frame loop pauses when hidden or unfocused and never runs under
// prefers-reduced-motion (one still frame instead).

const CELL_W = 6;
const CELL_H = 8;
// Ramp, sparse to dense. Rows are 5-bit masks, top to bottom (7 rows).
const RAMP = [
  [0, 0, 0, 0, 0, 0, 0],                                  // ' '
  [0, 0, 0, 0, 0, 0, 0b00100],                            // '.'
  [0, 0, 0b00100, 0, 0, 0b00100, 0],                      // ':'
  [0, 0, 0, 0b01110, 0, 0, 0],                            // '-'
  [0, 0, 0b11111, 0, 0b11111, 0, 0],                      // '='
  [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],    // '+'
  [0, 0b00100, 0b10101, 0b01110, 0b10101, 0b00100, 0],    // '*'
  [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010], // '#'
  [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011], // '%'
  [0b01110, 0b10001, 0b10111, 0b10101, 0b10111, 0b10000, 0b01111], // '@'
];
// Ground and tints (ABGR for little-endian Uint32 writes). Blue 650 family only.
const hex = value => {
  const n = Number.parseInt(value.slice(1), 16);
  return (255 << 24 | (n & 255) << 16 | (n >> 8 & 255) << 8 | n >> 16) >>> 0;
};
const GROUND = hex('#071334');
const TINTS = ['#13307c', '#1d4ed8', '#2563eb', '#3b82f6', '#60a5fa', '#93c5fd'].map(hex);
const PANDA_TINTS = ['#c7d7fe', '#e8eefc', '#f2f2f2', '#ffffff'].map(hex);
// The brand panda (web/assets/brand/pixel-panda-on-dark.svg) on its 16-unit grid.
const PANDA_LIGHT = [[5, 1, 6, 2], [1, 3, 4, 2], [11, 3, 4, 2], [1, 5, 2, 4], [13, 5, 2, 4], [1, 9, 14, 2],
  [5, 11, 2, 2], [9, 11, 2, 2], [1, 13, 4, 2], [11, 13, 4, 2], [5, 6, 2, 2], [9, 6, 2, 2]];
const PANDA_DARK = [[5, 3, 6, 2], [3, 5, 10, 4]];
const PANDA = (() => {
  const grid = new Uint8Array(256);
  for (const [x, y, w, h] of PANDA_DARK) for (let j = y; j < y + h; j++) for (let i = x; i < x + w; i++) grid[j * 16 + i] = 1;
  for (const [x, y, w, h] of PANDA_LIGHT) for (let j = y; j < y + h; j++) for (let i = x; i < x + w; i++) grid[j * 16 + i] = 2;
  return grid;
})();

// Value noise on an integer lattice, smoothstep-interpolated.
function lattice(x, y) {
  let n = Math.imul(x, 374761393) + Math.imul(y, 668265263) | 0;
  n = Math.imul(n ^ n >>> 13, 1274126177);
  return ((n ^ n >>> 16) >>> 0) / 4294967296;
}
function noise(x, y) {
  const xi = Math.floor(x), yi = Math.floor(y), xf = x - xi, yf = y - yi;
  const u = xf * xf * (3 - 2 * xf), v = yf * yf * (3 - 2 * yf);
  const a = lattice(xi, yi), b = lattice(xi + 1, yi), c = lattice(xi, yi + 1), d = lattice(xi + 1, yi + 1);
  return a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v;
}

export function mountAscii(canvas, {quiet = [], panda = true, intensity = 1} = {}) {
  const ctx = canvas.getContext('2d', {alpha: false});
  const motion = matchMedia('(prefers-reduced-motion: reduce)');
  let width = 0, height = 0, cols = 0, rows = 0, image = null, pixels = null;
  let glyphOf = null, tintOf = null, quietOf = null, pandaOf = null;
  let frame = 0, running = false, destroyed = false, start = performance.now(), paused = 0;
  let pointerX = -1e4, pointerY = -1e4, pointerLife = 0;
  const host = canvas.parentElement;

  function layout() {
    const rect = host.getBoundingClientRect();
    width = Math.max(CELL_W, Math.floor(rect.width));
    height = Math.max(CELL_H, Math.floor(rect.height));
    canvas.width = width;
    canvas.height = height;
    canvas.style.width = width + 'px';
    canvas.style.height = height + 'px';
    cols = Math.ceil(width / CELL_W);
    rows = Math.ceil(height / CELL_H);
    image = ctx.createImageData(width, height);
    pixels = new Uint32Array(image.data.buffer);
    pixels.fill(GROUND);
    glyphOf = new Int8Array(cols * rows).fill(-1);
    tintOf = new Int8Array(cols * rows).fill(-1);
    quietOf = new Float32Array(cols * rows).fill(1);
    pandaOf = new Int8Array(cols * rows);
    // Quiet zones (text over the field): elements whose boxes damp the flow.
    const origin = host.getBoundingClientRect();
    for (const element of quiet) {
      const box = element?.getBoundingClientRect?.();
      if (!box || !box.width) continue;
      const pad = 18;
      // A block that spans most of the width quiets the full row band, so no
      // stray columns survive at the panel edges.
      const wide = box.width > origin.width * 0.6;
      const x0 = wide ? 0 : Math.floor((box.left - origin.left - pad) / CELL_W), x1 = wide ? cols : Math.ceil((box.right - origin.left + pad) / CELL_W);
      const y0 = Math.floor((box.top - origin.top - pad) / CELL_H), y1 = Math.ceil((box.bottom - origin.top + pad) / CELL_H);
      for (let y = Math.max(0, y0 - 3); y < Math.min(rows, y1 + 3); y++) {
        for (let x = Math.max(0, x0 - 3); x < Math.min(cols, x1 + 3); x++) {
          const inside = y >= y0 && y < y1 && x >= x0 && x < x1;
          const edge = inside ? 0 : Math.max(Math.max(y0 - y, y - y1 + 1, 0), Math.max(x0 - x, x - x1 + 1, 0));
          quietOf[y * cols + x] = Math.min(quietOf[y * cols + x], inside ? 0.12 : 0.12 + edge * 0.29);
        }
      }
    }
    // Panda: as large as fits the upper field, centred, sampled per cell centre.
    if (panda) {
      const free = quiet.length ? Math.min(...quiet.map(e => e?.getBoundingClientRect?.().top ?? height).map(t => t - origin.top)) : height;
      const size = Math.max(0, Math.min(width * 0.72, (free - 40) * 0.82, 360));
      const left = (width - size) / 2, top = Math.max(24, (free - size) / 2 - 8);
      if (size >= 96) {
        for (let y = 0; y < rows; y++) for (let x = 0; x < cols; x++) {
          const u = Math.floor(((x + 0.5) * CELL_W - left) / size * 16), v = Math.floor(((y + 0.5) * CELL_H - top) / size * 16);
          if (u >= 0 && u < 16 && v >= 0 && v < 16) pandaOf[y * cols + x] = PANDA[v * 16 + u];
        }
        // Halo: the flow thins out over two cells around the mark.
        for (let y = 0; y < rows; y++) for (let x = 0; x < cols; x++) {
          if (pandaOf[y * cols + x]) continue;
          let near = 9;
          for (let j = -2; j <= 2; j++) for (let i = -2; i <= 2; i++) {
            const yy = y + j, xx = x + i;
            if (yy >= 0 && yy < rows && xx >= 0 && xx < cols && pandaOf[yy * cols + xx] === 2) near = Math.min(near, Math.max(Math.abs(i), Math.abs(j)));
          }
          if (near <= 2) quietOf[y * cols + x] *= near === 1 ? 0.15 : 0.5;
        }
      }
    }
  }

  function writeCell(index, glyph, tint) {
    if (glyphOf[index] === glyph && tintOf[index] === tint) return;
    glyphOf[index] = glyph;
    tintOf[index] = tint;
    const x0 = (index % cols) * CELL_W, y0 = Math.floor(index / cols) * CELL_H;
    const bits = RAMP[glyph & 15];
    const color = glyph & 16 ? PANDA_TINTS[tint] : TINTS[tint];
    for (let y = 0; y < CELL_H; y++) {
      const py = y0 + y;
      if (py >= height) break;
      const row = y >= 1 && y <= 7 ? bits[y - 1] : 0;
      let offset = py * width + x0;
      for (let x = 0; x < CELL_W; x++, offset++) {
        if (x0 + x >= width) break;
        pixels[offset] = x < 5 && row >> (4 - x) & 1 ? color : GROUND;
      }
    }
  }

  function render(time) {
    if (!pixels) return;
    const t = time / 1000;
    const pointerOn = pointerLife > 0;
    for (let y = 0; y < rows; y++) {
      const v = y * 0.072;
      for (let x = 0; x < cols; x++) {
        const index = y * cols + x;
        const shape = pandaOf[index];
        if (shape === 1) { writeCell(index, 0, 0); continue; }
        const u = x * 0.058;
        if (shape === 2) {
          // Panda body: dense glyphs with a slow diagonal light band passing through.
          const band = Math.sin((x * 0.9 + y * 1.2) * 0.1 - t * 0.9) * 0.5 + 0.5;
          writeCell(index, (band > 0.9 ? 9 : 7) | 16, Math.min(3, Math.floor(band * 3.99)));
          continue;
        }
        // Flow: warp the domain by a slower noise, then add travelling ribbons.
        const warp = noise(u * 0.7 + t * 0.035, v * 0.7 - t * 0.022);
        const field = noise(u + warp * 1.9 + t * 0.07, v - warp * 1.4 - t * 0.045);
        const ribbon = Math.sin((u * 1.25 + v * 0.85) * 2.4 + field * 5.5 - t * 0.55) * 0.5 + 0.5;
        let value = field * 0.46 + ribbon * ribbon * ribbon * 0.62 - 0.12;
        if (pointerOn) {
          const dx = (x + 0.5) * CELL_W - pointerX, dy = (y + 0.5) * CELL_H - pointerY;
          const d2 = dx * dx + dy * dy;
          if (d2 < 9000) value += (1 - d2 / 9000) * 0.3 * pointerLife;
        }
        value *= quietOf[index] * intensity;
        const level = Math.max(0, Math.min(9, Math.floor(value * 10)));
        writeCell(index, level, Math.max(0, Math.min(5, Math.floor(value * 6.5))));
      }
    }
    ctx.putImageData(image, 0, 0);
  }

  function tick(now) {
    frame = 0;
    if (!running || destroyed) return;
    if (pointerLife > 0) pointerLife = Math.max(0, pointerLife - 0.02);
    render(now - start);
    frame = requestAnimationFrame(tick);
  }
  function play() {
    if (running || destroyed || document.hidden || motion.matches) return;
    running = true;
    canvas.dataset.running = 'true';
    start = performance.now() - paused;
    frame = requestAnimationFrame(tick);
  }
  function stop() {
    if (running) paused = performance.now() - start;
    running = false;
    canvas.dataset.running = 'false';
    cancelAnimationFrame(frame);
    frame = 0;
  }
  function still() {
    render(paused || 12000);
  }
  // Hidden or unfocused window: hold the current frame, spend nothing.
  const onVisibility = () => (document.hidden ? stop() : play());
  const onBlur = () => stop();
  const onFocus = () => play();
  const onMotion = () => {
    if (motion.matches) { stop(); still(); } else play();
  };
  const onPointer = event => {
    const box = canvas.getBoundingClientRect();
    pointerX = event.clientX - box.left;
    pointerY = event.clientY - box.top;
    pointerLife = 1;
  };
  const resize = new ResizeObserver(() => {
    layout();
    if (!running) still();
  });
  resize.observe(host);
  layout();
  still();
  play();
  document.addEventListener('visibilitychange', onVisibility);
  window.addEventListener('blur', onBlur);
  window.addEventListener('focus', onFocus);
  motion.addEventListener('change', onMotion);
  host.addEventListener('pointermove', onPointer, {passive: true});

  return {
    relayout() { layout(); if (!running) still(); },
    get running() { return running; },
    destroy() {
      destroyed = true;
      stop();
      resize.disconnect();
      document.removeEventListener('visibilitychange', onVisibility);
      window.removeEventListener('blur', onBlur);
      window.removeEventListener('focus', onFocus);
      motion.removeEventListener('change', onMotion);
      host.removeEventListener('pointermove', onPointer);
    },
  };
}
