import { ascii, bayer, dither, noise, pour, raster, sea, sky, stencil } from './pixels.js';
import { lens, lightFollows } from './glass.js';
import { S } from './core.js';

const root = document.documentElement;
const night = matchMedia('(prefers-color-scheme:dark)');
const reduced = matchMedia('(prefers-reduced-motion:reduce)');
const color = (name) =>
  getComputedStyle(root)
    .getPropertyValue('--' + name)
    .trim();
export const palette = () => [0, 1, 2, 3, 4].map((i) => color('s' + i));
const mounted = new Map();
const selector = '.glass,.sea,.mark,.motif,.thumb,.primary,#sky,.loader';
function microphone(x, y, t) {
  const u = (x - 29.5) * 0.6,
    v = y - 8;
  const shell = Math.hypot(u, Math.max(0, Math.abs(v) - 4));
  const cradle = Math.hypot(u, Math.max(0, v));
  if (shell < 4.3) {
    const shade = (u + 4.3) / 8.6;
    return shell > 3.7
      ? 0.98
      : v < 1 && y % 2 === 0
        ? 0.16
        : 0.32 + 0.55 * (night.matches ? 1 - shade : shade);
  }
  if (
    (v >= 0 && Math.abs(cradle - 6.6) < 0.55) ||
    (v >= 7 && v <= 11 && Math.abs(u) < 0.65) ||
    (v === 12 && Math.abs(u) < 4)
  )
    return 0.94;
  const a = Math.abs(u);
  if (a < 9 || a > 17) return 0;
  const h =
    1 + Math.pow(Math.sin(a * 1.35 + t * 1.6), 2) * (17 - a) * (0.48 + Math.min(1, S.runtime.level * 4 || 0));
  return Math.abs(v) < h ? 0.95 - (Math.abs(v) / h) * 0.65 : 0;
}
function mount(el) {
  if (el.matches('.glass')) {
    const off = lightFollows(el),
      remove = el.matches('.glass-lens') ? lens(el) : null;
    return () => {
      off();
      remove?.();
    };
  }
  const P = palette();
  let clock,
    still = false,
    monitor = 0;
  function pixels(c, program, cols, rows, px, palette = P, fps = 10) {
    c.style.width = cols * px + 'px';
    c.style.height = rows * px + 'px';
    return dither(c, program, { cols, rows, palette, fps });
  }
  if (el.id === 'sky') {
    const w = Math.ceil(innerWidth / 3),
      h = Math.ceil(innerHeight / 3);
    clock = pixels(el, sky(w, h), w, h, 3);
    // Keep the current sky when the compositor misses successive frame budgets.
    let prev = 0,
      count = 0,
      late = 0;
    function measure(ms) {
      if (prev && ms - prev > 23) late++;
      prev = ms;
      if (++count === 45) {
        if (late >= 8) {
          clock.show(ms / 1000);
          el.dataset.running = 'false';
          return;
        }
        count = late = 0;
      }
      monitor = requestAnimationFrame(measure);
    }
    if (!document.hidden && !reduced.matches) monitor = requestAnimationFrame(measure);
  } else if (el.matches('.mark')) {
    const g = raster('superflow', { rows: innerWidth < 420 ? 15 : 20 });
    const inks = night.matches ? [P[2], P[4], P[3], color('spark')] : [P[0], P[0], P[1], color('spark')];
    clock = pixels(el, stencil(g, false), g.cols, g.rows, 2, inks);
    still = true;
    const icon = document.createElement('canvas'),
      letter = raster('S', { rows: 16 });
    const stamp = pixels(
      icon,
      stencil({ rows: 16, at: (x, y) => letter.at(x - 3, y) }, false),
      16,
      16,
      1,
      inks,
    );
    stamp.show();
    stamp.destroy();
    const link = document.querySelector('link[rel=icon]') || document.createElement('link');
    link.rel = 'icon';
    link.href = icon.toDataURL();
    document.head.append(link);
  } else if (el.matches('.motif')) {
    clock = ascii(el, microphone, { cols: 60, rows: 22 });
    still = !el.id;
  } else if (el.matches('.sea')) {
    el.dataset.height = String(el.clientHeight);
    el.textContent = '0'.repeat(50);
    const r = document.createRange();
    r.selectNodeContents(el);
    const cols = Math.ceil(el.clientWidth / (r.getBoundingClientRect().width / 50 || 6.6));
    const rows = Math.max(1, Math.ceil(el.clientHeight / 11));
    let level = 0;
    const wave = sea(cols, rows, () => level);
    clock = ascii(
      el,
      (x, y, t) => {
        if (!x && !y) level += ((S.runtime.level || 0) - level) * 0.45;
        return wave(x, y, t);
      },
      { cols, rows },
    );
  } else if (el.matches('.thumb')) {
    const seed = Array.from(el.dataset.seed).reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 997, 0);
    clock = pixels(el, (x, y) => noise(x * 0.16 + seed, y * 0.2 + seed * 0.3) * 0.8 + y * 0.03, 17, 12, 2);
    still = true;
  } else if (el.matches('.loader')) {
    clock = pixels(el, pour(48), 48, 6, 3, P.slice(1), 16);
  } else {
    const c = document.createElement('canvas');
    c.ariaHidden = 'true';
    el.append(c);
    const w = Math.ceil(el.offsetWidth / 2),
      h = Math.ceil(el.offsetHeight / 2);
    clock = pixels(c, (x, y) => (y / h < 0.7 + bayer(x, y) * 0.3 ? -1 : noise(x * 0.06, y * 0.1)), w, h, 2);
    still = true;
  }
  if (still || document.hidden || reduced.matches) clock.show();
  else clock.play();
  el.dataset.running = String(!still && !document.hidden && !reduced.matches);
  return () => {
    cancelAnimationFrame(monitor);
    clock.destroy();
    if (el.matches('.primary')) el.querySelector('canvas')?.remove();
  };
}
function sync(reset = false) {
  for (const [e, off] of mounted)
    if (
      reset ||
      (e.matches('.sea') && e.dataset.height !== String(e.clientHeight)) ||
      !e.isConnected ||
      e.closest('[hidden]') ||
      (e.matches('.primary') && !e.querySelector('canvas'))
    ) {
      off();
      mounted.delete(e);
    }
  for (const e of document.querySelectorAll(selector))
    if (!mounted.has(e) && e.offsetWidth && !e.closest('[hidden]')) mounted.set(e, mount(e));
}
function theme() {
  root.dataset.sky = night.matches ? 'night' : 'day';
}
theme();
Promise.all([document.fonts.load('450 20px "Instrument Sans"'), document.fonts.load('400 11px "Geist Mono"')])
  .then(() => document.fonts.ready)
  .catch(() => document.fonts.ready)
  .then(() => {
    let timer;
    const refresh = () => {
      clearTimeout(timer);
      timer = setTimeout(() => sync(true), 150);
    };
    window.addEventListener('resize', refresh);
    night.addEventListener('change', () => {
      theme();
      refresh();
    });
    reduced.addEventListener('change', () => sync(true));
    document.addEventListener('visibilitychange', () => sync(true));
    new MutationObserver((records) => {
      if (
        records.some(
          (r) =>
            r.type === 'attributes' ||
            [...r.addedNodes, ...r.removedNodes].some(
              (n) => n.nodeType === 1 && (n.matches(selector) || n.querySelector(selector)),
            ) ||
            (r.target.matches?.('.primary') && !r.target.querySelector('canvas')),
        )
      )
        sync();
    }).observe(document.body, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ['hidden'],
    });
    sync();
  });
