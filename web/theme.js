// Light is the default. Dark and Match macOS are explicit choices made in Settings.
import { dither, sky } from './pixels.js';
import { pixelIcon } from './icons.js';

const KEY = 'superflow.theme';
const CHOICES = [
  { id: 'light', label: 'Light', detail: 'Golden hour. The default.', skies: ['day'] },
  { id: 'dark', label: 'Dark', detail: 'Moonlight, for late sessions.', skies: ['night'] },
  { id: 'system', label: 'Match macOS', detail: 'Follows your Mac.', skies: ['day', 'night'] },
];
const root = document.documentElement;
const system = matchMedia('(prefers-color-scheme: dark)');
const listeners = new Set();
let choice = 'light';
try {
  const saved = localStorage.getItem(KEY);
  if (CHOICES.some((c) => c.id === saved)) choice = saved;
} catch {}

export const isNight = () => root.dataset.sky === 'night';
export const onTheme = (fn) => listeners.add(fn);

function paint() {
  const sky = choice === 'dark' || (choice === 'system' && system.matches) ? 'night' : 'day';
  if (root.dataset.sky === sky) return;
  root.dataset.sky = sky;
  for (const fn of listeners) fn();
}
/** The title bar is drawn by macOS, so it is told separately. null follows the system. */
function paintTitleBar() {
  window.__TAURI__?.window
    ?.getCurrentWindow()
    .setTheme(choice === 'system' ? null : choice)
    .catch((e) => console.warn('Title bar theme:', e?.message || e));
}
function setTheme(id) {
  choice = id;
  try {
    localStorage.setItem(KEY, id);
  } catch {}
  paint();
  paintTitleBar();
}
system.addEventListener('change', paint);
paint();
paintTitleBar();

/** A still, true-colour miniature of the app under one sky. */
function miniature(name) {
  const scene = document.createElement('span');
  scene.className = 'mini';
  scene.dataset.sky = name;
  const canvas = document.createElement('canvas');
  const sheets = ['side', 'main'].map((part) => {
    const sheet = document.createElement('span');
    sheet.className = 'mini-sheet mini-' + part;
    const behind = document.createElement('canvas');
    const copy = document.createElement('span');
    copy.className = 'mini-copy';
    sheet.append(behind, copy);
    return sheet;
  });
  scene.append(canvas, ...sheets);
  function draw() {
    const cols = Math.ceil(scene.clientWidth / 2),
      rows = Math.ceil(scene.clientHeight / 2);
    if (!cols || !rows) return;
    const style = getComputedStyle(scene);
    const palette = [0, 1, 2, 3, 4].map((i) => style.getPropertyValue('--s' + i).trim());
    for (const c of scene.querySelectorAll('canvas')) {
      c.style.width = cols * 2 + 'px';
      c.style.height = rows * 2 + 'px';
      const still = dither(c, sky(cols, rows), { cols, rows, palette });
      still.show();
      still.destroy();
    }
    for (const sheet of sheets) {
      const behind = sheet.firstChild;
      behind.style.left = -sheet.offsetLeft + 'px';
      behind.style.top = -sheet.offsetTop + 'px';
    }
  }
  const watch = new ResizeObserver(() => (scene.isConnected ? draw() : watch.disconnect()));
  watch.observe(scene);
  return scene;
}

export function themePicker() {
  const group = document.createElement('div');
  group.className = 'themes';
  group.setAttribute('role', 'radiogroup');
  group.setAttribute('aria-label', 'Theme');
  const tiles = CHOICES.map(({ id, label, detail, skies }) => {
    const tile = document.createElement('button');
    tile.type = 'button';
    tile.className = 'theme';
    tile.dataset.themeChoice = id;
    tile.setAttribute('role', 'radio');
    tile.setAttribute('aria-label', label);
    const view = document.createElement('span');
    view.className = 'theme-view';
    view.ariaHidden = 'true';
    view.append(...skies.map(miniature));
    const text = document.createElement('span');
    text.className = 'theme-text';
    const name = document.createElement('span');
    name.className = 'setting-name';
    name.textContent = label;
    const about = document.createElement('span');
    about.className = 'toggle-detail';
    about.id = 'theme-about-' + id;
    about.textContent = detail;
    tile.setAttribute('aria-describedby', about.id);
    text.append(name, about);
    const mark = document.createElement('span');
    mark.className = 'theme-mark';
    mark.append(pixelIcon('check'));
    tile.append(view, text, mark);
    tile.addEventListener('click', () => {
      setTheme(id);
      sync();
    });
    group.append(tile);
    return tile;
  });
  function sync() {
    tiles.forEach((tile, i) => {
      const on = CHOICES[i].id === choice;
      tile.setAttribute('aria-checked', String(on));
      tile.tabIndex = on ? 0 : -1;
    });
  }
  group.addEventListener('keydown', (e) => {
    const i = tiles.indexOf(document.activeElement),
      last = tiles.length - 1;
    const next = {
      ArrowRight: i === last ? 0 : i + 1,
      ArrowDown: i === last ? 0 : i + 1,
      ArrowLeft: i === 0 ? last : i - 1,
      ArrowUp: i === 0 ? last : i - 1,
      Home: 0,
      End: last,
    }[e.key];
    if (next === undefined) return;
    e.preventDefault();
    tiles[next].focus();
    tiles[next].click();
  });
  sync();
  return group;
}
