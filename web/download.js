const MODEL_STEPS = [
  { name: 'Nemotron 3.5', detail: 'Speech recognition', asset: 'nvidia.svg', kind: 'nvidia' },
  { name: 'S1-mini', detail: 'Transcript cleanup', asset: 's1-mini.webp', kind: 's1' },
  { name: 'Silero VAD', detail: 'Voice activity', asset: null, kind: 'silero' }
];

const MB = 1_000_000;
const ESTIMATED_TOTAL = 961_000_000;
const CELL = 5;
const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

function make(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function clamp(value, min, max) {
  return Math.min(max, Math.max(min, value));
}

function formatBytes(bytes) {
  return `${(bytes / MB).toFixed(1)} MB`;
}

function formatRate(bytesPerSecond) {
  if (bytesPerSecond < 50_000) return 'Estimating';
  const rate = bytesPerSecond / MB;
  return `${rate >= 100 ? rate.toFixed(0) : rate.toFixed(1)} MB/s`;
}

function formatRemaining(bytes, rate) {
  if (rate < 50_000) return 'Estimating time';
  const seconds = Math.ceil(bytes / rate);
  if (seconds < 60) return `${seconds} sec left`;
  if (seconds < 3600) return `${Math.ceil(seconds / 60)} min left`;
  return `${Math.floor(seconds / 3600)} hr ${Math.floor((seconds % 3600) / 60)} min left`;
}

function drawPixelLogo(canvas, image, kind) {
  const context = canvas.getContext('2d', { alpha: true });
  if (!context) return;
  const ratio = Math.min(window.devicePixelRatio || 1, 2);
  const displayWidth = canvas.clientWidth || 40;
  const displayHeight = canvas.clientHeight || 40;
  canvas.width = Math.round(displayWidth * ratio);
  canvas.height = Math.round(displayHeight * ratio);
  context.clearRect(0, 0, canvas.width, canvas.height);

  if (!image) {
    const pixel = 3 * ratio;
    context.fillStyle = '#0a0a0a';
    for (let x = 0; x < 5; x += 1) {
      const height = x === 2 ? 5 : x === 1 || x === 3 ? 3 : 1;
      for (let y = 0; y < height; y += 1) {
        context.fillRect((x + 1) * pixel, (6 - height + y) * pixel, pixel * 0.75, pixel * 0.75);
      }
    }
    return;
  }

  const source = document.createElement('canvas');
  const columns = 16;
  const rows = 16;
  source.width = columns;
  source.height = rows;
  const sourceContext = source.getContext('2d', { willReadFrequently: true });
  if (!sourceContext) return;

  sourceContext.clearRect(0, 0, columns, rows);
  sourceContext.imageSmoothingEnabled = true;
  if (kind === 'nvidia') {
    const sourceX = image.naturalWidth * 10 / 24;
    const sourceY = image.naturalHeight * 4 / 24;
    const sourceWidth = image.naturalWidth * 14 / 24;
    const sourceHeight = image.naturalHeight * 16 / 24;
    const logoWidth = rows * sourceWidth / sourceHeight;
    sourceContext.drawImage(image, sourceX, sourceY, sourceWidth, sourceHeight, (columns - logoWidth) / 2, 0, logoWidth, rows);
  } else {
    const sourceX = image.naturalWidth * 0.1;
    const sourceY = image.naturalHeight * 0.1;
    const sourceWidth = image.naturalWidth * 0.8;
    const sourceHeight = image.naturalHeight * 0.8;
    sourceContext.drawImage(image, sourceX, sourceY, sourceWidth, sourceHeight, 0, 0, columns, rows);
  }
  const pixels = sourceContext.getImageData(0, 0, columns, rows);
  for (let offset = 0; offset < pixels.data.length; offset += 4) {
    const alpha = pixels.data[offset + 3] / 255;
    const luminance = (pixels.data[offset] * 0.2126 + pixels.data[offset + 1] * 0.7152 + pixels.data[offset + 2] * 0.0722) / 255;
    const visibility = kind === 's1' ? clamp((luminance - 0.2) / 0.28, 0, 1) : 1;
    pixels.data[offset + 3] = Math.round(alpha * visibility * 255);
  }
  sourceContext.putImageData(pixels, 0, 0);

  context.imageSmoothingEnabled = false;
  const drawHeight = Math.min(canvas.height * 0.86, canvas.width * 0.86);
  const aspect = kind === 'nvidia' ? 14 / 16 : 1;
  const drawWidth = drawHeight * aspect;
  context.drawImage(source, (canvas.width - drawWidth) / 2, (canvas.height - drawHeight) / 2, drawWidth, drawHeight);
}

function loadLogo(kind, canvas) {
  const model = MODEL_STEPS.find((item) => item.kind === kind);
  if (!model?.asset) {
    drawPixelLogo(canvas, null, kind);
    return;
  }

  const image = new Image();
  image.decoding = 'async';
  image.onload = () => drawPixelLogo(canvas, image, kind);
  image.onerror = () => drawPixelLogo(canvas, null, kind);
  image.src = `./assets/brand/${model.asset}`;
}

export function mountDownloadExperience(container) {
  const stage = make('section', 'download-stage');
  stage.setAttribute('aria-label', 'Local model downloads');

  const heading = make('div', 'download-stage-heading');
  const headingCopy = make('div', 'download-stage-copy');
  const kicker = make('p', 'eyebrow', 'ON-DEVICE MODELS');
  const title = make('h2', 'download-stage-title', 'Preparing local models');
  const state = make('p', 'download-stage-state', 'Ready when you are');
  headingCopy.append(kicker, title, state);
  const brandCanvas = make('canvas', 'download-brand-pixel');
  brandCanvas.setAttribute('aria-hidden', 'true');
  heading.append(headingCopy, brandCanvas);

  const progressCanvas = make('canvas', 'download-pixel-progress');
  progressCanvas.setAttribute('aria-hidden', 'true');
  const readout = make('div', 'download-readout');
  const byteLabel = make('span', 'download-bytes', `0.0 MB of ~${formatBytes(ESTIMATED_TOTAL)}`);
  const rateLabel = make('span', 'download-rate', 'Estimating');
  const remainingLabel = make('span', 'download-remaining', 'Estimating time');
  readout.append(byteLabel, rateLabel, remainingLabel);

  const throughput = make('canvas', 'download-throughput');
  throughput.setAttribute('aria-hidden', 'true');
  const models = make('div', 'download-models');
  const rows = MODEL_STEPS.map((model) => {
    const row = make('div', 'download-model-row');
    row.dataset.model = model.kind;
    const icon = make('canvas', 'download-model-logo');
    icon.setAttribute('aria-hidden', 'true');
    const copy = make('div', 'download-model-copy');
    const name = make('span', 'download-model-name', model.name);
    const detail = make('span', 'download-model-detail', model.detail);
    copy.append(name, detail);
    const status = make('span', 'download-model-status', 'Waiting');
    row.append(icon, copy, status);
    models.append(row);
    return { icon, row, status };
  });

  stage.append(heading, progressCanvas, readout, throughput, models);
  container.replaceChildren(stage);
  loadLogo('nvidia', brandCanvas);
  for (const [index, model] of MODEL_STEPS.entries()) loadLogo(model.kind, rows[index].icon);

  const progressContext = progressCanvas.getContext('2d');
  const throughputContext = throughput.getContext('2d');
  let displayedProgress = 0;
  let targetProgress = 0;
  let frame = 0;
  let lastPaint = 0;
  let lastBytes = null;
  let lastTime = 0;
  let lastHistoryAt = 0;
  let speed = 0;
  const history = Array.from({ length: 40 }, () => 0);
  const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
  let accent = getComputedStyle(document.documentElement).getPropertyValue('--blue').trim() || '#2d7df2';

  function shadeBlue(factor) {
    const hex = accent.replace('#', '');
    const channels = [0, 2, 4].map((offset) => Math.round(Number.parseInt(hex.slice(offset, offset + 2), 16) * factor));
    return `rgb(${channels[0]} ${channels[1]} ${channels[2]})`;
  }

  function fitCanvas(canvas, height) {
    const ratio = Math.min(window.devicePixelRatio || 1, 2);
    const width = Math.max(1, Math.floor(canvas.clientWidth * ratio));
    const canvasHeight = Math.max(1, Math.floor(height * ratio));
    if (canvas.width !== width || canvas.height !== canvasHeight) {
      canvas.width = width;
      canvas.height = canvasHeight;
    }
    return ratio;
  }

  function drawProgress(now = 0) {
    if (!progressContext) return;
    const ratio = fitCanvas(progressCanvas, 20);
    const cell = CELL * ratio;
    const width = progressCanvas.width;
    const height = progressCanvas.height;
    const edge = Math.min(width, Math.floor(width * displayedProgress / cell) * cell);
    const solid = Math.max(edge - cell * 5, 0);
    progressContext.clearRect(0, 0, width, height);
    progressContext.fillStyle = '#050505';
    progressContext.fillRect(0, 0, width, height);

    if (solid > 0) {
      progressContext.fillStyle = shadeBlue(0.82);
      progressContext.fillRect(0, 0, solid, height);
      const glint = Math.floor((now / 90) % Math.max(1, solid / cell));
      progressContext.fillStyle = shadeBlue(1);
      progressContext.fillRect(glint * cell, 0, cell, height);
    }

    const columns = Math.max(0, Math.floor((edge - solid) / cell));
    const gridRows = Math.ceil(height / cell);
    for (let column = 0; column < columns; column += 1) {
      const x = edge - (column + 1) * cell;
      progressContext.fillStyle = shadeBlue(0.28 + (column + 1) * 0.18);
      for (let row = 0; row < gridRows; row += 1) {
        progressContext.fillRect(x, row * cell, cell, cell);
      }
    }

    // Ordered-dither tip: the tone-threshold idea from the old PixelField renderer.
    for (let row = 0; row < gridRows; row += 1) {
      for (let band = 0; band < 5; band += 1) {
        const threshold = BAYER[(row & 3) * 4 + (band & 3)] / 16;
        if (threshold >= 1 - band / 5) continue;
        progressContext.fillStyle = shadeBlue(0.5 - band * 0.08);
        progressContext.fillRect(edge + band * cell, row * cell, cell, cell);
      }
    }
  }

  function drawThroughput() {
    if (!throughputContext) return;
    const ratio = fitCanvas(throughput, 20);
    const cell = 4 * ratio;
    const gap = 2 * ratio;
    const columns = Math.max(1, Math.floor(throughput.width / (cell + gap)));
    const values = history.slice(-columns);
    const peak = Math.max(1, ...values);
    throughputContext.clearRect(0, 0, throughput.width, throughput.height);
    throughputContext.fillStyle = '#0a0a0a';
    throughputContext.fillRect(0, 0, throughput.width, throughput.height);
    for (let column = 0; column < values.length; column += 1) {
      const height = values[column] > 0 ? Math.max(1, Math.round(values[column] / peak * 4)) : 0;
      for (let row = 0; row < 4; row += 1) {
        const active = row >= 4 - height;
        throughputContext.fillStyle = active ? shadeBlue(row === 3 ? 1 : 0.58) : '#141414';
        throughputContext.fillRect(column * (cell + gap), (3 - row) * (cell + gap), cell, cell);
      }
    }
  }

  function animateProgress(now = 0) {
    frame = 0;
    if (reducedMotion.matches) {
      displayedProgress = targetProgress;
      drawProgress(now);
      return;
    }
    // The pixel field is capped at 90 fps; the browser's rAF rate is the ceiling.
    if (now - lastPaint < 1000 / 90) {
      frame = requestAnimationFrame(animateProgress);
      return;
    }
    lastPaint = now;
    displayedProgress += (targetProgress - displayedProgress) * 0.22;
    if (Math.abs(targetProgress - displayedProgress) < 0.001) displayedProgress = targetProgress;
    drawProgress(now);
    if (displayedProgress !== targetProgress) frame = requestAnimationFrame(animateProgress);
  }

  function identifyCurrentModel(snapshot) {
    if (snapshot.engine === 'ready') return MODEL_STEPS.length - 1;
    const name = (snapshot.model || '').toLowerCase();
    if (name.includes('silero')) return 2;
    if (name.includes('s1')) return 1;
    if (name.includes('nemotron') || name.includes('unpacking')) return 0;
    if (snapshot.engine === 'preparing') return 0;
    return -1;
  }

  function update(snapshot) {
    const total = Math.max(0, Number(snapshot.total) || 0);
    const bytes = clamp(Number(snapshot.bytes) || 0, 0, total || Number.MAX_SAFE_INTEGER);
    const ready = snapshot.engine === 'ready';
    const failed = snapshot.engine === 'failed';
    const current = identifyCurrentModel(snapshot);
    targetProgress = ready ? 1 : total ? clamp(bytes / total, 0, 1) : 0;

    if (snapshot.model?.toLowerCase().includes('s1')) title.textContent = 'S1-mini · Transcript cleanup';
    else if (snapshot.model?.toLowerCase().includes('silero')) title.textContent = 'Silero · Voice activity';
    else if (snapshot.model?.toLowerCase().includes('unpacking')) title.textContent = 'Verifying Nemotron 3.5';
    else if (snapshot.model?.toLowerCase().includes('nemotron')) title.textContent = 'NVIDIA Nemotron 3.5';
    else title.textContent = ready ? 'Models ready' : 'Preparing local models';

    state.textContent = ready
      ? 'Verified and ready on this Mac'
      : failed
        ? 'Download stopped · Try again'
        : snapshot.engine === 'preparing'
          ? snapshot.model || 'Checking installed files'
          : 'About 961 MB · Stored locally';

    byteLabel.textContent = ready ? 'All model files verified' : `${formatBytes(bytes)} of ${total ? formatBytes(total) : `~${formatBytes(ESTIMATED_TOTAL)}`}`;
    rateLabel.textContent = formatRate(speed);
    remainingLabel.textContent = ready ? 'Ready to use' : formatRemaining(Math.max(0, total - bytes), speed);

    rows.forEach(({ row, status }, index) => {
      const complete = ready || (current > index);
      const active = !ready && index === current;
      row.dataset.state = complete ? 'complete' : failed && active ? 'failed' : active ? 'active' : 'waiting';
      status.textContent = complete ? 'Ready' : failed && active ? 'Try again' : active ? 'Preparing' : 'Waiting';
    });

    if (total > 0 && lastBytes !== null && bytes >= lastBytes) {
      const now = performance.now();
      const elapsed = (now - lastTime) / 1000;
      if (elapsed > 0.05) {
        const observed = (bytes - lastBytes) / elapsed;
        speed += (observed - speed) * 0.35;
      }
      if (now - lastHistoryAt >= 1000) {
        history.push(speed);
        history.shift();
        lastHistoryAt = now;
      }
      lastTime = now;
      lastBytes = bytes;
    } else if (lastBytes === null) {
      lastBytes = bytes;
      lastTime = performance.now();
    }

    rateLabel.textContent = formatRate(speed);
    remainingLabel.textContent = ready ? 'Ready to use' : formatRemaining(Math.max(0, total - bytes), speed);
    drawThroughput();
    if (!frame) frame = requestAnimationFrame(animateProgress);
  }

  const resize = new ResizeObserver(() => {
    drawProgress();
    drawThroughput();
  });
  resize.observe(stage);
  reducedMotion.addEventListener('change', animateProgress);

  return {
    update,
    destroy() {
      resize.disconnect();
      reducedMotion.removeEventListener('change', animateProgress);
      if (frame) cancelAnimationFrame(frame);
      stage.remove();
    }
  };
}
