import {words} from './words.js';
// Shared state, IPC and DOM helpers. The runtime snapshot from Rust is the only
// source of truth for recording/engine state; nothing here invents values.
import {pixelIcon} from './icons.js';
import {playSound} from './sound.js';

const native = window.__TAURI__;
export const invoke = native?.core?.invoke;
export const hasNative = Boolean(invoke);
export const $ = id => document.getElementById(id);

export const S = {
  runtime: {seq: 0, phase: 'idle', engine: 'missing', error: '', level: 0, partial: '', final_text: '', insertion: '', bytes: 0, total: 0, model: ''},
  permissions: {},
  handsFree: false,
  hotkey: 'idle',
  hotkeyDown: false,
  soundEnabled: true,
  soundVolume: 100,
  asrLanguage: 'en',
  view: 'setup',
};
export const PERMISSIONS = [
  ['microphone', 'Microphone', 'Hears you only while you dictate.'],
  ['accessibility', 'Accessibility', 'Pastes the text where your cursor is.'],
  ['inputMonitoring', 'Input monitoring', 'Notices ⌃ ⌥ Space from any app.'],
];
export const allGranted = () => PERMISSIONS.every(([key]) => S.permissions[key] === 'granted');
export const active = () => ['starting', 'recording'].includes(S.runtime.phase);
export const processing = () => ['processing', 'normalizing', 'inserting'].includes(S.runtime.phase);
export const formatError = e => e?.message || String(e);

export async function call(name, args = {}) {
  if (!invoke) throw Error('Open the macOS app to use the local engine.');
  return invoke(name, args);
}
export function listen(name, handler) {
  return native?.event?.listen?.(name, event => handler(event.payload)) ?? Promise.resolve(() => {});
}

export function el(tag, text = '', className = '') {
  const node = document.createElement(tag);
  if (text) node.textContent = text;
  if (className) node.className = className;
  return node;
}
export function btn(text, action, className = 'secondary') {
  const node = el('button', text, className);
  node.type = 'button';
  node.addEventListener('click', action);
  return node;
}
export function keycaps(extra = '') {
  const row = el('div', '', 'keycaps ' + extra);
  row.setAttribute('aria-label', 'Control Option Space');
  for (const [glyph, name] of [['⌃', 'control'], ['⌥', 'option'], ['Space', 'space']]) {
    const cap = el('kbd', glyph, 'keycap');
    cap.dataset.key = name;
    row.append(cap);
  }
  return row;
}

let toastTimer = 0, toastAnimation = null;
export function toast(message, critical = false, glyph = critical ? 'attention' : 'complete') {
  clearTimeout(toastTimer);
  const node = $('toast');
  const copy=el('span')
  node.replaceChildren(pixelIcon(glyph),copy)
  words(copy,message)
  const hide=()=>{node.hidden=true}
  const resume=()=>{clearTimeout(toastTimer);if(!critical&&!node.matches(':hover,:focus-within'))toastTimer=setTimeout(hide,5000)}
  node.onmouseenter=node.onfocusin=()=>clearTimeout(toastTimer)
  node.onmouseleave=node.onfocusout=resume
  if(critical)node.append(btn('Dismiss',hide))
  node.dataset.tone = critical ? 'critical' : 'normal';
  node.hidden = false;
  toastAnimation?.cancel();
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
    toastAnimation = node.animate(
      [{opacity: 0, transform: 'translate(-50%, 6px)'}, {opacity: 1, transform: 'translate(-50%, 0)'}],
      {duration: 240, easing: 'cubic-bezier(.16,1,.3,1)'});
  }
  if (critical) void playSound('needs');
  resume();
}

export function statusText(view = S.view) {
  const r = S.runtime;
  if (view === 'workspace' && r.insertion === 'practice') return 'Ready to dictate';
  if (r.error && r.phase === 'failed') return r.error;
  if (r.phase === 'starting') return 'Starting microphone';
  if (active()) return S.hotkey === 'handsFree' ? 'Listening hands-free' : 'Listening';
  if (processing()) return r.phase === 'normalizing' ? 'Cleaning transcript' : r.phase === 'inserting' ? 'Inserting' : 'Transcribing';
  if (r.phase === 'complete') {
    return r.insertion === 'no_speech' ? 'No speech heard'
      : r.insertion === 'posted_unverified' ? 'Pasted · delivery unverified'
      : ['blocked', 'failed_before_delivery'].includes(r.insertion) ? 'Not inserted · text saved'
      : r.insertion === 'practice' ? 'Transcript ready'
      : r.insertion === 'confirmed' ? 'Inserted' : 'Saved';
  }
  return r.engine === 'ready' ? 'Ready to dictate' : r.engine === 'preparing' ? 'Preparing local models' : 'Models not installed';
}

export const reducedMotion = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
export function wordCount(text) {
  return (text || '').split(/\s+/).filter(w => /[\p{L}\p{N}]/u.test(w)).length;
}
export function formatDuration(seconds) {
  const s = Math.max(0, Math.round(seconds));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m ${String(s % 60).padStart(2, '0')}s`;
  return `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, '0')}m`;
}
