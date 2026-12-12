// Centre-out measured voice history. Physical-pixel cells, never fake speech.
// The ramp is Blue 650 only: the louder the row, the lighter the blue.
const RAMP = ['#1d4ed8', '#2563eb', '#3b82f6', '#60a5fa', '#93c5fd'];
const CENTER = '#bfdbfe';
const PEAK = '#dbeafe';
const MAX_FPS = 90;

export function meter() {
  const canvas = document.createElement('canvas');
  canvas.className = 'meter';
  canvas.setAttribute('aria-label', 'Microphone level');
  canvas.setAttribute('role', 'img');
  const ctx = canvas.getContext('2d');
  const motion = matchMedia('(prefers-reduced-motion: reduce)');
  const trail = new Float32Array(40);
  const peaks = new Float32Array(40);
  let level = 0, shown = 0, frame = 0, disposed = false, w = 1, h = 1, scale = 1, last = 0, shift = 0, lastPaint = 0;

  function schedule() {
    if (!frame && !disposed && !document.hidden) frame = requestAnimationFrame(draw);
  }

  function draw(time) {
    frame = 0;
    if (disposed || !canvas.isConnected || !ctx) return;
    const dt = last ? Math.min(64, time - last) : 16.7;
    last = time;
    shown = motion.matches ? level : shown + (level - shown) * (1 - Math.exp(-dt / (level > shown ? 18 : 85)));
    if (shown < .001) shown = 0;
    shift += dt;
    if (motion.matches) {
      trail.fill(shown);
      peaks.fill(shown);
    } else if (shift >= 11) {
      trail.copyWithin(1, 0, trail.length - 1);
      trail[0] = shown;
      peaks.copyWithin(1, 0, peaks.length - 1);
      peaks[0] = Math.max(shown, peaks[1] * .96);
      shift %= 11;
    }
    if (time - lastPaint < 1000 / MAX_FPS) {
      schedule();
      return;
    }
    lastPaint = time;

    ctx.clearRect(0, 0, w, h);
    const pitch = Math.max(3, Math.round(4 * scale));
    const pixel = Math.max(2, Math.round(2 * scale));
    const count = Math.max(1, Math.min(63, 2 * Math.floor((w - 32 * scale) / (2 * pitch)) + 1));
    const middle = (count - 1) / 2;
    const x0 = Math.round((w - (count - 1) * pitch - pixel) / 2);
    const y0 = Math.round((h - pixel) / 2);
    const maxHalf = Math.max(0, Math.min(11, Math.floor((h - pixel) / (2 * pitch))));

    ctx.fillStyle = '#0b1e4d';
    ctx.fillRect(x0, y0, (count - 1) * pitch + pixel, pixel);

    for (let i = 0; i < count; i++) {
      const distance = Math.abs(i - middle);
      const value = distance === 0 ? shown : trail[distance - 1] || 0;
      const taper = .32 + .68 * Math.cos(distance / Math.max(1, middle) * Math.PI / 2);
      const half = Math.max(0, Math.min(maxHalf, Math.round(Math.sqrt(value) * maxHalf * 1.8 * taper)));
      const peak = Math.max(0, Math.min(maxHalf, Math.round(Math.sqrt(peaks[distance - 1] || 0) * maxHalf * 1.8 * taper)));
      for (let y = -half; y <= half; y++) {
        const depth = half === 0 ? 0 : Math.abs(y) / half;
        ctx.fillStyle = distance === 0 ? CENTER : RAMP[Math.min(RAMP.length - 1, Math.floor(depth * RAMP.length))];
        ctx.fillRect(x0 + i * pitch, y0 + y * pitch, pixel, pixel);
      }
      if (peak > half) {
        ctx.fillStyle = PEAK;
        ctx.fillRect(x0 + i * pitch, y0 - peak * pitch, pixel, pixel);
        ctx.fillRect(x0 + i * pitch, y0 + peak * pitch, pixel, pixel);
      }
    }

    if (!motion.matches && (Math.abs(level - shown) > .0005 || trail.some(v => Math.abs(v - shown) > .0005))) schedule();
    else last = 0;
  }

  const resize = new ResizeObserver(entries => {
    const rect = entries[0].contentRect;
    scale = Math.min(devicePixelRatio || 1, 2);
    w = Math.max(1, Math.round(rect.width * scale));
    h = Math.max(1, Math.round(rect.height * scale));
    canvas.width = w;
    canvas.height = h;
    schedule();
  });
  resize.observe(canvas);
  const visible = () => {
    if (document.hidden) {
      cancelAnimationFrame(frame);
      frame = 0;
      last = 0;
    } else schedule();
  };
  document.addEventListener('visibilitychange', visible);

  return {
    canvas,
    set(value) {
      const next = Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0;
      if (next !== level) {
        level = next;
        schedule();
      }
    },
    destroy() {
      disposed = true;
      resize.disconnect();
      cancelAnimationFrame(frame);
      document.removeEventListener('visibilitychange', visible);
    }
  };
}
