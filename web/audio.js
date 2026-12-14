// Audio preview for one saved dictation: pixel waveform from Rust-precomputed
// multiresolution peaks (`session_preview`), bounded 5-second chunk playback
// (`session_audio_chunk` standalone-WAV sample slices, one decoded chunk at a
// time, next chunk prefetched), play/pause, pointer + keyboard scrubbing
// through a native range input, playhead anchored to the AudioContext clock.
// One preview plays at a time. Decoded chunks and peaks live in byte-budget
// caches shared across previews; destroying a preview (page change) cancels
// its in-flight loads and stops playback. A backend without the chunk
// commands falls back to the legacy whole-file `session_audio`, then to
// native `play_audio`.
import {pixelIcon} from './icons.js';

let context = null;
let current = null;           // the preview that is playing
const CHUNK_SECONDS = 5;
const CHUNK_SAMPLES = 16000 * CHUNK_SECONDS;
// Decoded-audio budget: 8 MiB of float32 mono 16 kHz ≈ 130 s of chunks,
// regardless of how many previews were opened before.
const CHUNK_BUDGET = 8 * 1024 * 1024;
const INFO_BUDGET = 4 * 1024 * 1024;
const chunks = new Map();       // `${id}\0${chunkIndex}` -> {buffer, bytes}
const chunkInflight = new Map();
let chunkBytes = 0;
const infos = new Map();        // id -> {entry, bytes}
const infoInflight = new Map();
let infoBytes = 0;

function audioContext() {
  if (!context) context = new AudioContext();
  return context;
}
export function stopAllAudio() {
  current?.pause();
}
const aborted = () => { const e = new Error('preview cancelled'); e.name = 'AbortError'; return e; };
const fmt = seconds => {
  const s = Math.max(0, Math.round(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
};

function putChunk(key, buffer) {
  const bytes = buffer.length * (buffer.numberOfChannels || 1) * 4;
  const old = chunks.get(key);
  if (old) { chunkBytes -= old.bytes; chunks.delete(key); }
  chunks.set(key, {buffer, bytes});
  chunkBytes += bytes;
  while (chunkBytes > CHUNK_BUDGET && chunks.size > 1) {
    const k = chunks.keys().next().value;
    chunkBytes -= chunks.get(k).bytes;
    chunks.delete(k);
  }
}
function fetchChunk(id, call, index, cancelled = () => false) {
  const key = id + '\0' + index;
  const hit = chunks.get(key);
  if (hit) { chunks.delete(key); chunks.set(key, hit); return Promise.resolve(hit.buffer); }
  const pending = chunkInflight.get(key);
  if (pending) return pending;
  const task = (async () => {
    const bytes = await call('session_audio_chunk', {id, startSample: index * CHUNK_SAMPLES, sampleCount: CHUNK_SAMPLES});
    if (cancelled()) throw aborted();
    const array = bytes instanceof ArrayBuffer ? bytes : new Uint8Array(bytes).buffer;
    const buffer = await audioContext().decodeAudioData(array.slice(0));
    if (cancelled()) throw aborted();
    putChunk(key, buffer);
    return buffer;
  })();
  chunkInflight.set(key, task);
  task.catch(() => {}).finally(() => { if (chunkInflight.get(key) === task) chunkInflight.delete(key); });
  return task;
}
const cachedChunk = (id, index) => chunks.has(id + '\0' + index);

function putInfo(id, entry) {
  const bytes = entry.levels.reduce((n, l) => n + l.length, 0) + 64;
  const old = infos.get(id);
  if (old) { infoBytes -= old.bytes; infos.delete(id); }
  infos.set(id, {entry, bytes});
  infoBytes += bytes;
  while (infoBytes > INFO_BUDGET && infos.size > 1) {
    const k = infos.keys().next().value;
    infoBytes -= infos.get(k).bytes;
    infos.delete(k);
  }
}
async function fetchInfo(id, call) {
  const hit = infos.get(id);
  if (hit) { infos.delete(id); infos.set(id, hit); return hit.entry; }
  const pending = infoInflight.get(id);
  if (pending) return pending;
  const task = (async () => {
    const res = await call('session_preview', {id});
    const levels = (res?.peaks || []).map(a => a instanceof Uint8Array ? a : Uint8Array.from(a || []));
    if (!levels.length || !res?.samples) throw Error('Preview info unavailable');
    const entry = {samples: res.samples, durationSec: Number(res.durationSeconds) || res.samples / 16000, levels};
    putInfo(id, entry);
    return entry;
  })();
  infoInflight.set(id, task);
  try { return await task; } finally { if (infoInflight.get(id) === task) infoInflight.delete(id); }
}

// Legacy fallback only: peak per column of one fully decoded buffer.
function peaksOf(buffer, count = 240) {
  const data = buffer.getChannelData(0);
  const out = new Float32Array(count);
  const span = data.length / count;
  let loudest = 1e-4;
  for (let i = 0; i < count; i++) {
    let peak = 0;
    const end = Math.min(data.length, Math.floor((i + 1) * span));
    for (let j = Math.floor(i * span); j < end; j++) {
      const v = data[j] < 0 ? -data[j] : data[j];
      if (v > peak) peak = v;
    }
    out[i] = peak;
    if (peak > loudest) loudest = peak;
  }
  for (let i = 0; i < count; i++) out[i] = Math.sqrt(out[i] / loudest);
  return out;
}

export function audioPreview({id, seconds, call, onError}) {
  const root = document.createElement('div');
  root.className = 'audio-preview';
  root.dataset.state = 'idle';
  const play = document.createElement('button');
  play.type = 'button';
  play.className = 'audio-play';
  play.setAttribute('aria-label', 'Play recording');
  play.append(pixelIcon('play'));
  const track = document.createElement('div');
  track.className = 'audio-track';
  const canvas = document.createElement('canvas');
  canvas.setAttribute('aria-hidden', 'true');
  const range = document.createElement('input');
  range.type = 'range';
  range.min = '0';
  range.max = '1000';
  range.step = '1';
  range.value = '0';
  range.setAttribute('aria-label', 'Playback position');
  track.append(canvas, range);
  const time = document.createElement('span');
  time.className = 'audio-time';
  time.textContent = fmt(seconds);
  root.append(play, track, time);

  const ctx2d = canvas.getContext('2d');
  let info = null, legacyBuffer = null, source = null, startedAt = 0, offset = 0, playing = false, frame = 0;
  let w = 0, h = 0, dpr = 1, fallback = false, hover = -1;
  let destroyed = false, playToken = 0;
  let chunkBuffer = null, chunkIndex = -1, chunkStartSec = 0;
  let pooled = null, pooledLevel = null, pooledColumns = 0;
  const duration = () => info?.durationSec || legacyBuffer?.duration || seconds || 0;
  const position = () => (playing && source && chunkBuffer
    ? Math.min(duration(), chunkStartSec + Math.max(0, audioContext().currentTime - startedAt))
    : offset);

  function levelFor(columns) {
    const levels = info?.levels;
    if (!levels?.length) return null;
    return levels.find(l => l.length >= columns) || levels[levels.length - 1];
  }
  // Max-pool the chosen precomputed level down to canvas columns. Cached per
  // (level, width): the 60 fps playhead only repaints colours.
  function pooledFor(columns) {
    const level = levelFor(columns);
    if (!level) return null;
    if (pooled && pooledLevel === level && pooledColumns === columns) return pooled;
    const data = new Float32Array(columns);
    for (let c = 0; c < columns; c++) {
      const a = Math.floor(c * level.length / columns);
      const b = Math.min(level.length, Math.max(a + 1, Math.floor((c + 1) * level.length / columns)));
      let m = 0;
      for (let i = a; i < b; i++) if (level[i] > m) m = level[i];
      data[c] = m / 255;
    }
    pooled = data; pooledLevel = level; pooledColumns = columns;
    return data;
  }
  function fit() {
    dpr = Math.max(1, Math.round(devicePixelRatio || 1));
    const box = canvas.getBoundingClientRect();
    w = Math.max(1, Math.round(box.width * dpr));
    h = Math.max(1, Math.round(box.height * dpr));
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
  }
  function draw() {
    if (!w) fit();
    ctx2d.clearRect(0, 0, w, h);
    const cell = 2 * dpr, step = 3 * dpr;
    const columns = Math.max(1, Math.floor((w + dpr) / step));
    const pooledPeaks = pooledFor(columns);
    const hasPeaks = Boolean(info);
    const rowsHalf = Math.max(1, Math.floor((h / step - 1) / 2));
    const mid = Math.floor(h / 2 / step) * step;
    const played = duration() ? position() / duration() * columns : 0;
    for (let c = 0; c < columns; c++) {
      const value = pooledPeaks ? pooledPeaks[c] : 0;
      const half = pooledPeaks ? Math.round(value * rowsHalf) : 0;
      const lit = c < played;
      const hot = hover >= 0 && Math.abs(c - hover * columns) < 1;
      ctx2d.fillStyle = hot ? '#f2f2f2' : lit ? '#2563eb' : hasPeaks ? '#3a3a3a' : '#1f1f1f';
      for (let r = -half; r <= half; r++) ctx2d.fillRect(c * step, mid + r * step, cell, cell);
    }
  }
  function loop() {
    frame = 0;
    draw();
    const p = position();
    time.textContent = playing ? `-${fmt(duration() - p)}` : fmt(duration());
    if (!range.matches(':active')) range.value = String(Math.round(duration() ? p / duration() * 1000 : 0));
    range.setAttribute('aria-valuetext', `${fmt(p)} of ${fmt(duration())}`);
    if (playing) frame = requestAnimationFrame(loop);
  }
  function setState(state) {
    root.dataset.state = state;
    const icon = state === 'playing' ? 'pause' : 'play';
    if (play.firstChild?.dataset.glyph !== icon) play.replaceChildren(pixelIcon(icon));
    play.setAttribute('aria-label', state === 'playing' ? 'Pause recording' : 'Play recording');
    play.setAttribute('aria-pressed', String(state === 'playing'));
  }
  function stopSource() {
    if (source) { source.onended = null; try { source.stop(); } catch {} source.disconnect(); source = null; }
  }
  async function loadInfo() {
    if (info) return true;
    try { info = await fetchInfo(id, call); return true; } catch { return false; }
  }
  async function loadLegacy() {
    if (legacyBuffer) return true;
    const bytes = await call('session_audio', {id});
    const array = bytes instanceof ArrayBuffer ? bytes : new Uint8Array(bytes).buffer;
    legacyBuffer = await audioContext().decodeAudioData(array.slice(0));
    if (destroyed) throw aborted();
    info = {
      samples: Math.round(legacyBuffer.duration * 16000),
      durationSec: legacyBuffer.duration,
      levels: [Uint8Array.from(peaksOf(legacyBuffer), v => Math.round(v * 255))],
    };
    return true;
  }
  async function ensure() {
    if (destroyed || info || legacyBuffer) return;
    setState('loading');
    if (await loadInfo()) {
      if (destroyed) return;
      if (!playing && root.dataset.state === 'loading') setState('idle');
      draw();
      return;
    }
    try { await loadLegacy(); } catch (error) {
      if (destroyed) return;
      fallback = true;
      setState('fallback');
      root.dataset.reason = String(error?.message || error);
      return;
    }
    if (destroyed) return;
    if (!playing && root.dataset.state === 'loading') setState('idle');
    draw();
  }
  async function getChunk(index, cancelled) {
    if (legacyBuffer) return legacyBuffer;
    return fetchChunk(id, call, index, cancelled);
  }
  function prefetch(index) {
    if (legacyBuffer || destroyed) return;
    const dur = duration();
    if (!dur || index * CHUNK_SECONDS >= dur) return;
    void fetchChunk(id, call, index, () => destroyed).catch(() => {});
  }
  async function nativeFallback(token, reason) {
    if (destroyed || token !== playToken) return;
    fallback = true;
    playing = false;
    setState('fallback');
    root.dataset.reason = String(reason?.message || reason);
    try { await call('play_audio', {id}); } catch (error) { onError?.(error); }
  }
  async function startChunk(index, intra, token) {
    let buffer;
    try { buffer = await getChunk(index, () => destroyed || token !== playToken); }
    catch (error) { if (destroyed || token !== playToken) return false; throw error; }
    if (!buffer || destroyed || token !== playToken) return false;
    const ctx = audioContext();
    if (ctx.state === 'suspended') {
      await ctx.resume();
      if (destroyed || token !== playToken) return false;
    }
    stopSource();
    chunkBuffer = buffer;
    chunkIndex = index;
    chunkStartSec = legacyBuffer ? 0 : index * CHUNK_SECONDS;
    const src = ctx.createBufferSource();
    src.buffer = buffer;
    src.connect(ctx.destination);
    src.onended = () => { if (source === src && playing) void advance(token); };
    source = src;
    startedAt = ctx.currentTime;
    src.start(0, intra);
    playing = true;
    offset = chunkStartSec + intra;
    setState('playing');
    if (!frame) frame = requestAnimationFrame(loop);
    prefetch(index + 1);
    return true;
  }
  async function advance(token) {
    if (destroyed || token !== playToken) return;
    const endedAt = chunkStartSec + (chunkBuffer ? chunkBuffer.duration : 0);
    playing = false;
    source = null;
    if (legacyBuffer || endedAt >= duration() - 0.02) {
      offset = 0;
      chunkBuffer = null;
      chunkIndex = -1;
      setState('idle');
      loop();
      return;
    }
    offset = endedAt;
    if (!cachedChunk(id, chunkIndex + 1)) setState('loading');
    try {
      const started = await startChunk(chunkIndex + 1, 0, token);
      if (!started && !destroyed && token === playToken && !playing) { setState('idle'); loop(); }
    }
    catch (error) {
      if (destroyed || token !== playToken) return;
      chunkBuffer = null;
      setState('idle');
      root.dataset.reason = String(error?.message || error);
      loop();
    }
  }
  async function start() {
    if (destroyed) return;
    if (current && current !== api) current.pause();
    current = api;
    const token = ++playToken;
    setState('loading');
    const dur = duration();
    if (dur > 0 && offset >= dur - 0.02) offset = 0;
    const target = offset;
    const index = legacyBuffer ? 0 : Math.floor(target / CHUNK_SECONDS);
    const intra = legacyBuffer ? target : target - index * CHUNK_SECONDS;
    // Info (peaks scan) and the first chunk fetch concurrently: first sound
    // must not wait for a whole-file peaks pass on long recordings.
    const infoP = (info || legacyBuffer) ? Promise.resolve(true) : loadInfo();
    const chunkP = legacyBuffer ? Promise.resolve(legacyBuffer)
      : getChunk(index, () => destroyed || token !== playToken).catch(() => null);
    let buffer = await chunkP;
    if (destroyed || token !== playToken) return;
    if (!buffer) {
      const infoOk = await infoP;
      if (destroyed || token !== playToken) return;
      if (!infoOk) {
        try { await loadLegacy(); } catch (error) { await nativeFallback(token, error); return; }
        if (destroyed || token !== playToken) return;
        buffer = legacyBuffer;
      } else {
        await nativeFallback(token, 'Chunked preview unavailable');
        return;
      }
    }
    try {
      const started = await startChunk(legacyBuffer ? 0 : index, legacyBuffer ? target : intra, token);
      if (!started && !destroyed && token === playToken && !playing && root.dataset.state === 'loading') setState('idle');
    } catch (error) { await nativeFallback(token, error); }
  }
  function pause() {
    playToken++;
    if (playing && source) offset = position();
    playing = false;
    stopSource();
    chunkBuffer = null;
    if (root.dataset.state !== 'fallback') setState('idle');
    loop();
  }
  function seek(fraction) {
    const dur = duration();
    if (!dur) return;
    const wasPlaying = playing;
    const wasLoading = root.dataset.state === 'loading';
    offset = Math.max(0, Math.min(1, fraction)) * dur;
    if (wasPlaying) { playToken++; stopSource(); playing = false; chunkBuffer = null; }
    loop();
    if (wasPlaying || wasLoading) void start();
  }
  const toggle = () => (playing || root.dataset.state === 'loading' ? pause() : void start());

  play.addEventListener('click', toggle);
  range.addEventListener('input', () => { void loadInfo(); seek(Number(range.value) / 1000); });
  range.addEventListener('pointermove', event => {
    const box = range.getBoundingClientRect();
    hover = Math.max(0, Math.min(1, (event.clientX - box.left) / box.width));
    if (!playing) draw();
  });
  range.addEventListener('pointerleave', () => { hover = -1; if (!playing) draw(); });
  range.addEventListener('keydown', event => {
    if (event.key === ' ' || event.key === 'Enter') { event.preventDefault(); toggle(); return; }
    // Shift+arrows scrub by seconds; plain arrows keep the native 1/1000 step.
    if (event.shiftKey && (event.key === 'ArrowRight' || event.key === 'ArrowLeft')) {
      event.preventDefault();
      void loadInfo();
      const steps = Math.max(1, Math.round(10 / Math.max(duration(), 1) * 1000));
      const next = Number(range.value) + (event.key === 'ArrowRight' ? steps : -steps);
      range.value = String(Math.max(0, Math.min(1000, next)));
      seek(Number(range.value) / 1000);
    }
  });
  const resize = new ResizeObserver(() => { fit(); draw(); });
  resize.observe(canvas);

  const api = {
    root,
    pause,
    load: ensure,
    get playing() { return playing; },
    get loaded() { return Boolean(info || legacyBuffer); },
    destroy() {
      destroyed = true;
      playToken++;
      playing = false;
      stopSource();
      chunkBuffer = null;
      if (current === api) current = null;
      resize.disconnect();
      cancelAnimationFrame(frame);
      frame = 0;
    },
  };
  return api;
}
