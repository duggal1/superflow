import { ascii, voice } from './pixels.js';
export function meter() {
  const canvas = document.createElement('pre');
  canvas.className = 'ascii meter';
  canvas.ariaHidden = 'true';
  const levels = new Array(24).fill(0);
  const clock = ascii(canvas, voice(levels, 5), { cols: 24, rows: 5, fps: 18 });
  clock.play();
  return {
    canvas,
    set(value) {
      levels.shift();
      levels.push(Math.min(1, Math.sqrt(value || 0) * 2));
    },
    destroy: clock.destroy,
  };
}
