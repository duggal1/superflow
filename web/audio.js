// Audio preview for one saved dictation: pixel waveform from the real journaled
// audio (`session_audio` returns the session's 16 kHz WAV bytes), play/pause,
// pointer + keyboard scrubbing through a native range input, 60 fps playhead.
// One preview plays at a time. If the backend cannot hand over the bytes (very
// long recordings) the control falls back to native playback via `play_audio`.
import {pixelIcon} from './icons.js';

let context = null;
let current = null;           // the preview that is playing
const cache = new Map();      // id -> Promise<{buffer, peaks}>

function audioContext() {
  if (!context) context = new AudioContext();
  return context;
}
export function stopAllAudio() {
  current?.pause();
}
const fmt = seconds => {
  const s = Math.max(0, Math.round(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
};

// Peak per column of the decoded signal: max |x| over the column's span,
// normalised to the loudest column so quiet takes are still readable.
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

async function load(call, id) {
  if (!cache.has(id)) {
    const task = (async () => {
      const bytes = await call('session_audio', {id});
      const array = bytes instanceof ArrayBuffer ? bytes : new Uint8Array(bytes).buffer;
      const buffer = await audioContext().decodeAudioData(array.slice(0));
      return {buffer, peaks: peaksOf(buffer)};
    })();
    cache.set(id, task);
    task.catch(() => cache.delete(id));
    if (cache.size > 24) cache.delete(cache.keys().next().value);
  }
  return cache.get(id);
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
  let peaks = null, buffer = null, source = null, startedAt = 0, offset = 0, playing = false, frame = 0;
  let w = 0, h = 0, dpr = 1, fallback = false, hover = -1;
  const duration = () => buffer?.duration || seconds || 0;
  const position = () => (playing ? Math.min(duration(), offset + audioContext().currentTime - startedAt) : offset);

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
    const rowsHalf = Math.max(1, Math.floor((h / step - 1) / 2));
    const mid = Math.floor(h / 2 / step) * step;
    const played = duration() ? position() / duration() * columns : 0;
    for (let c = 0; c < columns; c++) {
      const value = peaks ? peaks[Math.min(peaks.length - 1, Math.floor(c / columns * peaks.length))] : 0;
      const half = peaks ? Math.round(value * rowsHalf) : 0;
      const lit = c < played;
      const hot = hover >= 0 && Math.abs(c - hover * columns) < 1;
      ctx2d.fillStyle = hot ? '#f2f2f2' : lit ? '#2563eb' : peaks ? '#3a3a3a' : '#1f1f1f';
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
  async function ensure() {
    if (buffer || fallback) return;
    setState('loading');
    try {
      ({buffer, peaks} = await load(call, id));
      setState('idle');
      draw();
    } catch (error) {
      fallback = true;
      setState('fallback');
      root.dataset.reason = String(error?.message || error);
    }
  }
  async function start() {
    await ensure();
    if (fallback) {
      try { await call('play_audio', {id}); } catch (error) { onError?.(error); }
      return;
    }
    if (current && current !== api) current.pause();
    current = api;
    const ctx = audioContext();
    if (ctx.state === 'suspended') await ctx.resume();
    if (offset >= duration() - 0.02) offset = 0;
    stopSource();
    source = ctx.createBufferSource();
    source.buffer = buffer;
    source.connect(ctx.destination);
    source.onended = () => { if (playing) { playing = false; offset = 0; setState('idle'); loop(); } };
    startedAt = ctx.currentTime;
    source.start(0, offset);
    playing = true;
    setState('playing');
    if (!frame) frame = requestAnimationFrame(loop);
  }
  function pause() {
    if (!playing) return;
    offset = position();
    playing = false;
    stopSource();
    setState('idle');
    loop();
  }
  function seek(fraction) {
    const was = playing;
    if (was) { stopSource(); playing = false; }
    offset = Math.max(0, Math.min(1, fraction)) * duration();
    if (was) void start(); else loop();
  }

  play.addEventListener('click', () => (playing ? pause() : void start()));
  range.addEventListener('input', () => { void ensure().then(() => seek(Number(range.value) / 1000)); });
  range.addEventListener('pointermove', event => {
    const box = range.getBoundingClientRect();
    hover = Math.max(0, Math.min(1, (event.clientX - box.left) / box.width));
    if (!playing) draw();
  });
  range.addEventListener('pointerleave', () => { hover = -1; if (!playing) draw(); });
  range.addEventListener('keydown', event => {
    if (event.key === ' ' || event.key === 'Enter') { event.preventDefault(); playing ? pause() : void start(); }
  });
  const resize = new ResizeObserver(() => { fit(); draw(); });
  resize.observe(canvas);

  const api = {
    root,
    pause,
    load: ensure,
    get playing() { return playing; },
    get loaded() { return Boolean(buffer); },
    destroy() {
      pause();
      if (current === api) current = null;
      resize.disconnect();
      cancelAnimationFrame(frame);
    },
  };
  return api;
}
