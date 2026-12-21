import { pour, dither } from './pixels.js';
import { palette } from './ascii.js';
// Paint only confirmed bytes. The pour changes color between progress events.
import { pixelIcon } from './icons.js';

// Byte ranges mirror src-tauri/src/models.rs (cumulative `report` offsets).
const MODELS = [
  {
    key: 'nemotron',
    name: 'Nemotron 3.5',
    by: 'NVIDIA',
    role: 'Speech recognition',
    size: 475_274_007,
    logo: './assets/brand/nvidia-px.png',
  },
  {
    key: 's1',
    name: 'S1 Mini',
    by: 'Superwhisper',
    role: 'Transcript cleanup',
    size: 484_219_808,
    logo: './assets/brand/s1-mini-px.png',
  },
  { key: 'silero', name: 'Silero VAD', by: 'Silero', role: 'Voice activity', size: 1_807_522, logo: null },
];
const TOTAL = MODELS.reduce((sum, m) => sum + m.size, 0);
let offset = 0;
for (const model of MODELS) {
  model.start = offset;
  offset += model.size;
}

const make = (tag, className, text) => {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
};
const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));
export const formatMB = (bytes) => {
  const mb = bytes / 1e6;
  return mb >= 100 ? `${Math.round(mb)} MB` : `${mb.toFixed(1)} MB`;
};
export function pixelBar(canvas) {
  let bar,
    amount = 0;
  function fit() {
    bar?.destroy();
    const cols = Math.max(1, Math.floor(canvas.clientWidth / 2)),
      rows = Math.max(1, Math.floor(canvas.clientHeight / 2));
    bar = dither(
      canvas,
      pour(cols, () => amount),
      { cols, rows, palette: palette().slice(1), fps: 16 },
    );
  }
  return {
    fit,
    draw(fraction, { live, now } = {}) {
      if (!bar) fit();
      amount = fraction;
      bar.show(live ? now / 1000 : 8);
    },
    destroy() {
      bar?.destroy();
    },
  };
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
  const cards = MODELS.map((model) => {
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
    return { model, card, state, bar: pixelBar(mini) };
  });
  root.append(head, barCanvas, readout, list);
  container.replaceChildren(root);
  const bar = pixelBar(barCanvas);

  const motion = matchMedia('(prefers-reduced-motion: reduce)');
  let total = TOTAL,
    shown = 0,
    engine = 'missing',
    label = '';
  let frame = 0,
    last = 0,
    rate = 0,
    lastBytes = -1,
    lastAt = 0,
    firstAt = 0,
    ariaPercent = -1;

  function paint(now) {
    const fraction = total ? shown / total : 0;
    const live = engine === 'preparing' && !motion.matches;
    bar.draw(engine === 'ready' ? 1 : fraction, { live, now, failed: engine === 'failed' });
    for (const { model, bar: mini } of cards) {
      const local = engine === 'ready' ? 1 : clamp((shown - model.start) / model.size, 0, 1);
      mini.draw(local, { failed: engine === 'failed' && local < 1 && shown >= model.start });
    }
    const pct = engine === 'ready' ? 100 : Math.floor(fraction * 100);
    if (pct !== ariaPercent) percent.textContent = `${pct}%`;
    if (pct !== ariaPercent) {
      ariaPercent = pct;
      barCanvas.setAttribute('aria-valuenow', String(pct));
    }
  }
  function tick(now) {
    frame = 0;
    if (!last || now - last >= 60 || engine !== 'preparing' || motion.matches) {
      paint(now);
      last = now;
    }
    if (engine === 'preparing' && !motion.matches) frame = requestAnimationFrame(tick);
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
    if (bytes < shown) {
      rate = firstAt = lastAt = last = 0;
      lastBytes = -1;
    }
    shown = bytes;
    // Throughput: exponential smoothing over real byte deltas (time constant ~1.5 s).
    const now = performance.now();
    if (engine === 'preparing' && lastBytes >= 0 && bytes > lastBytes && now > lastAt) {
      const sample = (bytes - lastBytes) / ((now - lastAt) / 1000);
      const k = 1 - Math.exp(-(now - lastAt) / 1500);
      rate = rate ? rate + (sample - rate) * k : sample;
      if (!firstAt) firstAt = now;
    }
    if (bytes !== lastBytes) {
      lastBytes = bytes;
      lastAt = now;
    }

    const ready = engine === 'ready';
    const failed = engine === 'failed';
    root.dataset.state = engine;
    bytesLabel.textContent = ready
      ? `${formatMB(total)} verified on this Mac`
      : `${formatMB(bytes)} of ${formatMB(total)}`;
    const steady = firstAt && now - firstAt > 1200 && rate > 0;
    rateLabel.textContent =
      ready || failed
        ? ''
        : steady
          ? `${(rate / 1e6).toFixed(rate >= 1e8 ? 0 : 1)} MB/s`
          : engine === 'preparing'
            ? 'Measuring speed'
            : '';
    const remaining = (total - bytes) / rate;
    etaLabel.textContent = ready
      ? ''
      : failed
        ? snapshot.error || 'Download stopped'
        : steady && Number.isFinite(remaining)
          ? remaining < 60
            ? `${Math.ceil(remaining)} s left`
            : `${Math.ceil(remaining / 60)} min left`
          : '';

    const lower = label.toLowerCase();
    for (const { model, card, state } of cards) {
      const done =
        ready ||
        (bytes >= model.start + model.size && !(model.key === 'nemotron' && lower.includes('unpacking')));
      const active = !ready && !done && bytes >= model.start && engine === 'preparing';
      const status = done
        ? 'done'
        : failed && bytes >= model.start
          ? 'failed'
          : active
            ? 'active'
            : 'waiting';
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
        state.replaceChildren(
          ...(status === 'done'
            ? [pixelIcon('check'), document.createTextNode(text)]
            : [document.createTextNode(text)]),
        );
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
      bar.destroy();
      for (const c of cards) c.bar.destroy();
      cancelAnimationFrame(frame);
      root.remove();
    },
    // Test hook: the value actually drawn this frame.
    get shownBytes() {
      return shown;
    },
  };
}
