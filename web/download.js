// Models step: three model cards and one pixel progress bar, all driven by the
// real `runtime` snapshot bytes. The drawn value follows the measured bytes with
// a critically damped spring at display rate, but is clamped so it can never
// run ahead of the bytes on disk and never moves backwards.
import {pixelIcon} from './icons.js';

// Byte ranges mirror src-tauri/src/models.rs (cumulative `report` offsets).
const MODELS = [
  {key: 'nemotron', name: 'Nemotron 3.5', by: 'NVIDIA', role: 'Speech recognition', size: 475_274_007, logo: './assets/brand/nvidia-px.png'},
  {key: 's1', name: 'S1 Mini', by: 'Superwhisper', role: 'Transcript cleanup', size: 484_219_808, logo: './assets/brand/s1-mini-px.png'},
  {key: 'silero', name: 'Silero VAD', by: 'Silero', role: 'Voice activity', size: 1_807_522, logo: null},
];
const TOTAL = MODELS.reduce((sum, m) => sum + m.size, 0);
let offset = 0;
for (const model of MODELS) { model.start = offset; offset += model.size; }

const make = (tag, className, text) => {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
};
const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));
export const formatMB = bytes => {
  const mb = bytes / 1e6;
  return mb >= 100 ? `${Math.round(mb)} MB` : `${mb.toFixed(1)} MB`;
};
const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

// Pixel bar: square cells on the device-pixel grid. Fractional progress lights
// the leading column through an ordered dither, so the edge moves every frame
// while every lit pixel stays a hard cell.
export function pixelBar(canvas, {rows = 3, pitch = 4} = {}) {
  const ctx = canvas.getContext('2d');
  let w = 0, h = 0, dpr = 1;
  function fit() {
    dpr = Math.max(1, Math.round(devicePixelRatio || 1));
    const box = canvas.getBoundingClientRect();
    w = Math.max(1, Math.round(box.width * dpr));
    h = Math.max(1, Math.round(box.height * dpr));
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
  }
  function draw(fraction, {live = false, now = 0, failed = false} = {}) {
    if (!w) fit();
    const step = pitch * dpr, cell = step - dpr;
    const columns = Math.max(1, Math.floor((w + dpr) / step));
    const y0 = Math.floor((h - (rows * step - dpr)) / 2);
    const exact = clamp(fraction, 0, 1) * columns;
    const full = Math.floor(exact), partial = exact - full;
    const glint = live && full > 6 ? Math.floor((now / 22) % (full + 24)) - 12 : -99;
    ctx.clearRect(0, 0, w, h);
    for (let c = 0; c < columns; c++) {
      const x = c * step;
      for (let r = 0; r < rows; r++) {
        let color = '#161616';
        if (c < full) {
          const head = full - c;
          color = failed ? '#7f1d1d' : head === 1 && live ? '#93c5fd' : head === 2 && live ? '#60a5fa' : Math.abs(c - glint) < 2 ? '#3b82f6' : '#2563eb';
        } else if (c === full && partial > BAYER[(r & 3) * 4 + (c & 3)] / 16) {
          color = failed ? '#7f1d1d' : '#60a5fa';
        }
        ctx.fillStyle = color;
        ctx.fillRect(x, y0 + r * step, cell, cell);
      }
    }
  }
  return {fit, draw};
}

function logoTile(model) {
  const tile = make('span', 'model-logo');
  if (model.logo) {
    const img = make('img');
    img.src = model.logo;
    img.alt = '';
    img.width = 48;
    img.height = 48;
    img.decoding = 'async';
    tile.append(img);
  } else {
    tile.append(pixelIcon('wave'));
  }
  tile.setAttribute('aria-hidden', 'true');
  return tile;
}

export function mountDownloadExperience(container) {
  const root = make('section', 'models');
  root.setAttribute('aria-label', 'Local models');
  const head = make('div', 'models-head');
  const title = make('p', 'models-total', `${formatMB(TOTAL)} · downloaded once, checked with SHA-256`);
  const percent = make('span', 'models-percent', '0%');
  head.append(title, percent);
  const barCanvas = make('canvas', 'models-bar');
  barCanvas.setAttribute('role', 'progressbar');
  barCanvas.setAttribute('aria-label', 'Model download');
  barCanvas.setAttribute('aria-valuemin', '0');
  barCanvas.setAttribute('aria-valuemax', '100');
  const readout = make('div', 'models-readout');
  const bytesLabel = make('span', 'models-bytes', '');
  const rateLabel = make('span', 'models-rate', '');
  const etaLabel = make('span', 'models-eta', '');
  readout.append(bytesLabel, rateLabel, etaLabel);
  const list = make('div', 'model-cards');
  const cards = MODELS.map(model => {
    const card = make('div', 'model-card');
    card.dataset.model = model.key;
    const copy = make('div', 'model-copy');
    const name = make('span', 'model-name', model.name);
    const by = make('span', 'model-by', `${model.by} · ${model.role} · ${formatMB(model.size)}`);
    copy.append(name, by);
    const state = make('span', 'model-state');
    const mini = make('canvas', 'model-bar');
    mini.setAttribute('aria-hidden', 'true');
    card.append(logoTile(model), copy, state, mini);
    list.append(card);
    return {model, card, state, bar: pixelBar(mini, {rows: 1, pitch: 4})};
  });
  root.append(head, barCanvas, readout, list);
  container.replaceChildren(root);
  const bar = pixelBar(barCanvas, {rows: 3, pitch: 4});

  const motion = matchMedia('(prefers-reduced-motion: reduce)');
  let measured = 0, total = TOTAL, shown = 0, velocity = 0, engine = 'missing', label = '';
  let frame = 0, last = 0, rate = 0, lastBytes = -1, lastAt = 0, firstAt = 0, ariaPercent = -1;
  let initialised = false;

  function paint(now) {
    const fraction = total ? shown / total : 0;
    const live = engine === 'preparing' && !motion.matches;
    bar.draw(engine === 'ready' ? 1 : fraction, {live, now, failed: engine === 'failed'});
    for (const {model, bar: mini} of cards) {
      const local = engine === 'ready' ? 1 : clamp((shown - model.start) / model.size, 0, 1);
      mini.draw(local, {failed: engine === 'failed' && local < 1 && shown >= model.start});
    }
    const pct = engine === 'ready' ? 100 : Math.floor(fraction * 100);
    percent.textContent = `${pct}%`;
    if (pct !== ariaPercent) { ariaPercent = pct; barCanvas.setAttribute('aria-valuenow', String(pct)); }
  }
  function tick(now) {
    frame = 0;
    const dt = last ? Math.min(0.05, (now - last) / 1000) : 1 / 60;
    last = now;
    if (motion.matches) shown = measured;
    else {
      // Critically damped spring (omega 11/s) toward the measured bytes.
      const omega = 11;
      velocity += (-omega * omega * (shown - measured) - 2 * omega * velocity) * dt;
      const next = clamp(shown + velocity * dt, shown, measured);
      if (next === measured || next === shown) velocity = 0;
      shown = Math.abs(measured - next) < total * 1e-5 ? measured : next;
    }
    paint(now);
    if (shown !== measured || engine === 'preparing') frame = requestAnimationFrame(tick);
    else last = 0;
  }
  function schedule() {
    if (!frame) frame = requestAnimationFrame(tick);
  }

  function update(snapshot) {
    engine = snapshot.engine;
    label = snapshot.model || '';
    total = Number(snapshot.total) || TOTAL;
    const bytes = engine === 'ready' ? total : clamp(Number(snapshot.bytes) || 0, 0, total);
    if (!initialised || engine === 'ready') {
      // Already-installed models: show the finished state, never replay a fill.
      if (engine === 'ready') shown = measured = total;
      initialised = true;
    }
    if (bytes >= measured) measured = bytes;
    // Throughput: exponential smoothing over real byte deltas (time constant ~1.5 s).
    const now = performance.now();
    if (engine === 'preparing' && lastBytes >= 0 && bytes > lastBytes && now > lastAt) {
      const sample = (bytes - lastBytes) / ((now - lastAt) / 1000);
      const k = 1 - Math.exp(-(now - lastAt) / 1500);
      rate = rate ? rate + (sample - rate) * k : sample;
      if (!firstAt) firstAt = now;
    }
    if (bytes !== lastBytes) { lastBytes = bytes; lastAt = now; }

    const ready = engine === 'ready';
    const failed = engine === 'failed';
    root.dataset.state = engine;
    bytesLabel.textContent = ready ? `${formatMB(total)} verified on this Mac` : `${formatMB(bytes)} of ${formatMB(total)}`;
    const steady = firstAt && now - firstAt > 1200 && rate > 0;
    rateLabel.textContent = ready || failed ? '' : steady ? `${(rate / 1e6).toFixed(rate >= 1e8 ? 0 : 1)} MB/s` : engine === 'preparing' ? 'Measuring speed' : '';
    const remaining = (total - bytes) / rate;
    etaLabel.textContent = ready ? '' : failed ? (snapshot.error || 'Download stopped') : steady && Number.isFinite(remaining)
      ? remaining < 60 ? `${Math.ceil(remaining)} s left` : `${Math.ceil(remaining / 60)} min left` : '';

    const lower = label.toLowerCase();
    for (const {model, card, state} of cards) {
      const done = ready || bytes >= model.start + model.size && !(model.key === 'nemotron' && lower.includes('unpacking'));
      const active = !ready && !done && bytes >= model.start && engine === 'preparing';
      const status = done ? 'done' : failed && bytes >= model.start ? 'failed' : active ? 'active' : 'waiting';
      if (card.dataset.state !== status) card.dataset.state = status;
      let text = 'Waiting';
      if (status === 'done') text = 'Verified';
      else if (status === 'failed') text = 'Stopped';
      else if (status === 'active') {
        if (lower.includes('unpacking')) text = 'Unpacking';
        else if (lower.includes('verifying')) text = 'Verifying';
        else text = `${Math.floor(clamp((bytes - model.start) / model.size, 0, 1) * 100)}%`;
      } else if (engine === 'missing') text = 'Not installed';
      if (state.textContent !== text) {
        state.replaceChildren(...(status === 'done' ? [pixelIcon('check'), document.createTextNode(text)] : [document.createTextNode(text)]));
      }
    }
    schedule();
  }

  const resize = new ResizeObserver(() => {
    bar.fit();
    for (const c of cards) c.bar.fit();
    paint(performance.now());
  });
  resize.observe(root);

  return {
    update,
    destroy() {
      resize.disconnect();
      cancelAnimationFrame(frame);
      root.remove();
    },
    // Test hook: the value actually drawn this frame.
    get shownBytes() { return shown; },
  };
}
