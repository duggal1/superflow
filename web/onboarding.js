// Entry module: setup flow (6 steps) + boot + native event wiring.
// Steps are built once on entry and patched in place on every update, so a
// snapshot or permission change never rebuilds the step or shifts its layout.
import {mountDownloadExperience} from './download.js';
import {mountAscii} from './ascii.js';
import {playSound, setSound, blockSound, unlockSound, setVolume} from './sound.js';
import {meter} from './waveform.js';
import {pixelIcon} from './icons.js';
import {S, $, PERMISSIONS, allGranted, active, processing, call, listen, el, btn, keycaps, toast, statusText, formatError, hasNative, reducedMotion} from './core.js';
import {openWorkspace, workspaceSnapshot, workspacePermissions, workspaceHotkey, workspaceVisible} from './workspace.js';

const TITLES = ['Speak.\nIt types.', 'Permissions', 'Local models', 'Your shortcut', 'Try dictation', 'Ready to flow.'];
const NAMES = ['Welcome', 'Permissions', 'Models', 'Shortcut', 'Practice', 'Ready'];
const next = $('next'), back = $('back'), statusLine = $('status'), progress = $('progress'), stage = $('stage');
let step = 0, busy = false, shortcutPassed = false, shortcutArmed = false, practicePassed = false;
let pendingPermission = null, watchKey = null, watchUntil = 0, watchTimer = 0, permissionNotice = '';
let current = null;           // {node, sync, destroy}
let identity = null;
let hoverCue = 'classic';
try { if (localStorage.getItem('superflow.hoverCue') === 'mech') hoverCue = 'mech'; } catch {}
let lastHover = -Infinity;
export const getHoverCue = () => hoverCue;
export function setHoverCue(id) { hoverCue = id; try { localStorage.setItem('superflow.hoverCue', id); } catch {} }

function say(message = '') { if (statusLine.textContent !== message) statusLine.textContent = message; }

// ---------- permissions ----------
const STATE_LABEL = {granted: 'Granted', restricted: 'Restricted', inconsistent: 'Check Settings', denied: 'Open Settings', notGranted: 'Open Settings', notDetermined: 'Allow', unknown: 'Check Settings'};
export function permissionRows() {
  const list = el('div', '', 'permission-list');
  const rows = PERMISSIONS.map(([key, label, reason]) => {
    const row = el('div', '', 'permission-row');
    row.dataset.permission = key;
    const icon = el('span', '', 'permission-icon');
    icon.append(pixelIcon(key));
    const copy = el('div', '', 'permission-copy');
    copy.append(el('span', label, 'permission-name'), el('span', reason, 'permission-reason'));
    const action = btn('', () => void request(key), 'permission-action');
    const badge = el('span', '', 'permission-badge');
    badge.append(pixelIcon('check'), document.createTextNode('Granted'));
    badge.setAttribute('aria-hidden', 'true');
    const slot = el('div', '', 'permission-slot');
    slot.append(action, badge);
    row.append(icon, copy, slot);
    list.append(row);
    return {key, label, row, action};
  });
  const notice = el('p', '', 'permission-notice');
  notice.setAttribute('role', 'status');
  list.append(notice);
  function sync() {
    for (const {key, label, row, action} of rows) {
      const state = S.permissions[key] || 'unknown';
      if (row.dataset.state !== state) {
        const was = row.dataset.state;
        row.dataset.state = state;
        if (state === 'granted' && was && was !== 'granted' && !reducedMotion()) {
          row.classList.remove('just-granted');
          void row.offsetWidth;
          row.classList.add('just-granted');
        }
      }
      // "Waiting…" only while the IPC itself is in flight. Once it settles the
      // grant watch runs in the background and the button is a deliberate retry.
      const waiting = pendingPermission === key;
      row.dataset.waiting = String(waiting && state !== 'granted');
      const text = waiting && state !== 'granted' ? 'Waiting…' : STATE_LABEL[state];
      if (action.textContent !== text) action.textContent = text;
      action.hidden = state === 'granted';
      action.disabled = busy || Boolean(pendingPermission) || !hasNative || state === 'restricted';
      action.setAttribute('aria-label', `${text}: ${label}`);
      row.setAttribute('aria-label', `${label}: ${state === 'granted' ? 'granted' : 'not granted'}`);
    }
    if (notice.textContent !== permissionNotice) notice.textContent = permissionNotice;
  }
  sync();
  return {node: list, sync};
}
function applyPermissions(result) {
  const wasReady = allGranted();
  const changed = PERMISSIONS.some(([key]) => S.permissions[key] !== result[key]);
  S.permissions = {...result};
  if (pendingPermission && S.permissions[pendingPermission] === 'granted') pendingPermission = null;
  if (watchKey && S.permissions[watchKey] === 'granted') { watchKey = null; clearTimeout(watchTimer); }
  const values = Object.values(S.permissions);
  permissionNotice = values.includes('inconsistent') ? 'macOS reports conflicting access. Check System Settings; relaunch if it persists.'
    : values.includes('restricted') ? 'Microphone access is restricted by a device policy.'
    : watchKey ? `Turn on Superflow in System Settings › ${PERMISSIONS.find(([k]) => k === watchKey)?.[1]}. This updates by itself.` : '';
  if (changed || !pendingPermission) syncAll();
  if (S.view === 'workspace') {
    workspacePermissions();
    if (!wasReady && allGranted() && !active()) call('repair_shortcut').catch(e => toast(formatError(e), true));
  }
}
let refreshToken = 0;
export async function refreshPermissions() {
  if (!hasNative) { say('Native permissions require the macOS app.'); return; }
  const token = ++refreshToken;
  try {
    const result = await call('permission_status');
    if (token === refreshToken) applyPermissions(result);
  } catch (e) { if (token === refreshToken) say(formatError(e)); }
}
// Push is primary (Swift observers → `permissions` event). This slow poll is
// only a fallback while a grant is pending.
function watchPermission(key) {
  clearTimeout(watchTimer);
  watchKey = key;
  watchUntil = Date.now() + 180000;
  const tick = async () => {
    if (watchKey !== key) return;
    if (Date.now() > watchUntil) { watchKey = null; permissionNotice = 'Not granted yet. Open Settings to try again.'; syncAll(); return; }
    if (!document.hidden) await refreshPermissions();
    if (watchKey === key) watchTimer = setTimeout(tick, 2000);
  };
  watchTimer = setTimeout(tick, 2000);
}
function stopWatch() { clearTimeout(watchTimer); pendingPermission = null; watchKey = null; permissionNotice = ''; }
let fastWatch = false;   // native starts in slow mode (native::register)
export function setPermissionWatch(fast) {
  if (!hasNative || fastWatch === fast) return;
  fastWatch = fast;
  call('watch_permissions', {fast}).catch(e => console.warn(formatError(e)));
}
// Backstop only: the native side bounds its own wait and normally settles in
// well under a second. If the IPC ever hangs, pending state must still clear.
const PERMISSION_REQUEST_TIMEOUT_MS = 10000;
let permissionInFlight = null;   // {key, promise}; duplicate clicks join this flight
function withTimeout(promise, ms) {
  return Promise.race([promise, new Promise((_, reject) => setTimeout(() => reject(Error('Permission request timed out. Try again.')), ms))]);
}
function request(key) {
  if (!hasNative) return Promise.resolve();
  if (permissionInFlight) return permissionInFlight.promise;
  if (busy) return Promise.resolve();
  const promise = (async () => {
    busy = true;
    pendingPermission = key;
    permissionNotice = '';
    syncAll();
    try {
      await withTimeout(call('request_permission', {permission: key, settings: S.permissions[key] !== 'notDetermined'}), PERMISSION_REQUEST_TIMEOUT_MS);
      await refreshPermissions();
      if (S.permissions[key] !== 'granted') {
        pendingPermission = null;
        watchPermission(key);
        permissionNotice = `Turn on Superflow in System Settings › ${PERMISSIONS.find(([k]) => k === key)?.[1]}. This updates by itself.`;
      }
    } catch (e) {
      pendingPermission = null;
      if (watchKey === key) { watchKey = null; clearTimeout(watchTimer); }
      permissionNotice = formatError(e);
      toast(formatError(e), true);
    } finally {
      busy = false;
      if (pendingPermission === key) pendingPermission = null;
      if (permissionInFlight?.promise === promise) permissionInFlight = null;
      syncAll();
    }
  })();
  permissionInFlight = {key, promise};
  return promise;
}

// ---------- steps ----------
function heading(i) {
  const h = el('h1', TITLES[i]);
  h.tabIndex = -1;
  h.id = 'heading';
  return h;
}
function sub(text) { return el('p', text, 'setup-subtitle'); }
function line(glyph, text) {
  const row = el('li', '', 'benefit');
  row.append(pixelIcon(glyph), el('span', text));
  return row;
}
function summaryRow(label, ok, detail) {
  const row = el('div', '', 'summary-row');
  row.dataset.ok = String(ok);
  const mark = el('span', '', 'summary-mark');
  mark.append(pixelIcon(ok ? 'check' : 'attention'));
  row.append(mark, el('span', label, 'summary-label'), el('span', detail, 'summary-detail'));
  return row;
}
function handsFreeRow() {
  const row = el('div', '', 'toggle-row');
  const copy = el('div', '', 'toggle-copy');
  copy.append(el('span', 'Hands-free', 'toggle-title'), el('span', 'Double-press ⌃ ⌥ Space to keep listening. Press once to stop.', 'toggle-detail'));
  const toggle = btn('', async () => {
    const value = !S.handsFree;
    toggle.disabled = true;
    try { await call('set_hands_free', {enabled: value}); S.handsFree = value; sync(); }
    catch (e) { toast(formatError(e), true); }
    finally { toggle.disabled = !hasNative; }
  }, 'pixel-switch');
  toggle.setAttribute('role', 'switch');
  toggle.append(el('span', '', 'pixel-switch-knob'));
  const sync = () => {
    toggle.setAttribute('aria-checked', String(S.handsFree));
    toggle.setAttribute('aria-label', 'Hands-free dictation');
    toggle.disabled = !hasNative;
  };
  sync();
  row.append(copy, toggle);
  return {node: row, sync};
}
export {handsFreeRow};

const STEPS = [
  () => {
    const node = el('div');
    const list = el('ul', '', 'benefits');
    list.append(line('hold', 'Hold ⌃ ⌥ Space in any app, speak, release.'),
      line('mark', 'Cleaned up by OpenWhispr, right on this Mac.'),
      line('History', 'Every dictation saved, searchable, offline.'));
    node.append(heading(0), sub('Private dictation, processed on this Mac.'), list);
    return {node};
  },
  () => {
    const node = el('div');
    const rows = permissionRows();
    node.append(heading(1), sub('Three switches in macOS. Each row updates the moment you flip it.'), rows.node);
    return {node, sync: rows.sync, watch: true};
  },
  () => {
    const node = el('div');
    const mount = el('div', '', 'download-mount');
    node.append(heading(2), sub('Two open models, run on your CPU. Nothing leaves this Mac.'), mount);
    const download = mountDownloadExperience(mount);
    download.update(S.runtime);
    return {node, sync: () => download.update(S.runtime), destroy: () => download.destroy()};
  },
  () => {
    const node = el('div');
    const caps = keycaps('large');
    const note = el('p', '', 'shortcut-note');
    const hands = handsFreeRow();
    node.append(heading(3), sub('One shortcut, from any app.'), caps, note, hands.node);
    const sync = () => {
      caps.dataset.down = String(S.hotkeyDown);
      caps.dataset.verified = String(shortcutPassed);
      const text = shortcutPassed ? 'Shortcut verified.' : shortcutArmed ? 'Hold ⌃ ⌥ Space, then let go.' : 'Test it once so we know macOS lets it through.';
      if (note.textContent !== text) note.textContent = text;
      note.dataset.ok = String(shortcutPassed);
      hands.sync();
    };
    sync();
    return {node, sync};
  },
  () => {
    const node = el('div');
    const live = meter();
    live.set(S.runtime.level);
    const output = el('div', '', 'practice-output');
    output.id = 'practice-output';
    output.setAttribute('aria-live', 'polite');
    const placeholder = 'Your words appear here.';
    node.append(heading(4), sub('Press Start, say a sentence, then Stop.'), live.canvas, output);
    const sync = () => {
      live.set(active() ? S.runtime.level : 0);
      const text = S.runtime.final_text || S.runtime.partial || '';
      output.dataset.empty = String(!text);
      const shown = text || placeholder;
      if (output.textContent !== shown) output.textContent = shown;
      node.dataset.phase = S.runtime.phase;
    };
    sync();
    return {node, sync, destroy: () => live.destroy()};
  },
  () => {
    const node = el('div');
    const rows = el('div', '', 'summary');
    rows.append(
      summaryRow('Permissions', allGranted(), allGranted() ? 'All three granted' : 'Missing access'),
      summaryRow('Models', S.runtime.engine === 'ready', S.runtime.engine === 'ready' ? 'Verified on this Mac' : 'Not ready'),
      summaryRow('Shortcut', shortcutPassed, shortcutPassed ? (S.handsFree ? 'Hold or double-press' : 'Hold to talk') : 'Not tested'),
      summaryRow('Practice', practicePassed, practicePassed ? 'Transcript received' : 'Not done'));
    node.append(heading(5), sub('Your shortcut works everywhere. Dictation stays on this Mac.'), keycaps(), rows);
    return {node};
  },
];

function footer() {
  back.hidden = step === 0;
  back.disabled = busy || active() || processing();
  let label = 'Continue', disabled = busy;
  if (step === 0) label = 'Get started';
  if (step === 1) disabled = busy || !allGranted();
  if (step === 2) {
    const engine = S.runtime.engine;
    label = engine === 'ready' ? 'Continue' : engine === 'preparing' ? 'Downloading…' : engine === 'failed' ? 'Try again' : 'Download models';
    disabled = busy || engine === 'preparing' || !hasNative;
  }
  if (step === 3) { label = shortcutPassed ? 'Continue' : shortcutArmed ? 'Waiting for shortcut…' : 'Test shortcut'; disabled = busy || !hasNative || (shortcutArmed && !shortcutPassed); }
  if (step === 4) {
    label = active() ? 'Stop' : processing() ? 'Transcribing…' : practicePassed ? 'Continue' : 'Start';
    disabled = busy || processing() || !hasNative || S.runtime.engine !== 'ready';
  }
  if (step === 5) { label = 'Open Superflow'; disabled = busy || !practicePassed || S.runtime.engine !== 'ready' || !shortcutPassed; }
  if (next.textContent !== label) next.textContent = label;
  next.disabled = disabled;
  next.dataset.recording = String(step === 4 && active());
  $('step-count').textContent = `${String(step + 1).padStart(2, '0')} / 06`;
  const dots = progress.children;
  for (let i = 0; i < dots.length; i++) {
    const state = i < step ? 'complete' : i === step ? 'current' : '';
    if (dots[i].dataset.state !== state) dots[i].dataset.state = state;
    if (i === step) dots[i].setAttribute('aria-current', 'step'); else dots[i].removeAttribute('aria-current');
  }
}
function syncAll() {
  if (S.view !== 'setup') { workspacePermissions(); return; }
  current?.sync?.();
  footer();
}
function show(index, direction = 1) {
  const previous = current;
  step = index;
  current = STEPS[step]();
  const node = current.node;
  node.className = 'step';
  node.dataset.step = NAMES[step].toLowerCase();
  setPermissionWatch(Boolean(current.watch));
  if (previous && !reducedMotion()) {
    const old = previous.node;
    old.removeAttribute('id');
    old.setAttribute('aria-hidden', 'true');
    old.inert = true;
    stage.append(node);
    old.animate([{opacity: 1, transform: 'translateY(0)'}, {opacity: 0, transform: `translateY(${-8 * direction}px)`}],
      {duration: 140, easing: 'cubic-bezier(.4,0,1,1)', fill: 'forwards'}).finished.then(() => { old.remove(); previous.destroy?.(); });
    node.animate([{opacity: 0, transform: `translateY(${12 * direction}px)`}, {opacity: 1, transform: 'translateY(0)'}],
      {duration: 320, delay: 70, easing: 'cubic-bezier(.16,1,.3,1)', fill: 'backwards'});
  } else {
    previous?.node.remove();
    previous?.destroy?.();
    stage.append(node);
  }
  node.id = 'content';
  footer();
  requestAnimationFrame(() => node.querySelector('h1')?.focus({preventScroll: true}));
}

async function record() {
  try {
    if (active()) await call('end_dictation');
    else if (!processing()) { practicePassed = false; await call('begin_dictation', {practice: S.view === 'setup'}); }
    await refreshRuntime();
  } catch (e) { say(formatError(e)); toast(formatError(e), true); }
}
export {record};
async function advance() {
  if (busy) return;
  if (step === 1 && !allGranted()) return;
  if (step === 2 && S.runtime.engine !== 'ready') {
    try { await call('prepare_models'); await refreshRuntime(); } catch (e) { say(formatError(e)); }
    return;
  }
  if (step === 3 && !shortcutPassed) {
    busy = true; footer();
    try { await call('arm_shortcut'); shortcutArmed = true; say(''); }
    catch (e) { say(formatError(e)); }
    finally { busy = false; syncAll(); }
    return;
  }
  if (step === 4 && !practicePassed) { await record(); return; }
  if (step === 5) {
    busy = true; footer();
    try { await call('finish_setup'); enterWorkspace(); }
    catch (e) { say(formatError(e)); }
    finally { busy = false; if (S.view === 'setup') footer(); }
    return;
  }
  stopWatch();
  say('');
  show(step + 1, 1);
  if (step === 1) await refreshPermissions();
  if (step === 3) { try { shortcutPassed = await call('shortcut_verified'); syncAll(); } catch (e) { say(formatError(e)); } }
}
next.addEventListener('click', advance);
back.addEventListener('click', () => {
  if (busy || step === 0 || active() || processing()) return;
  stopWatch();
  say('');
  show(step - 1, -1);
  if (step === 1) void refreshPermissions();
});

function enterWorkspace() {
  S.view = 'workspace';
  current?.destroy?.();
  current = null;
  identity?.destroy();
  identity = null;
  document.querySelector('.shell').hidden = true;
  setPermissionWatch(false);
  openWorkspace({record, refreshPermissions, setPermissionWatch, permissionRows, handsFreeRow, getHoverCue, setHoverCue});
  void refreshPermissions();
}

// ---------- runtime ----------
function applySnapshot(s) {
  if ((s.seq ?? 0) < (S.runtime.seq ?? 0)) return;
  const old = S.runtime;
  S.runtime = s;
  blockSound(active() || processing());
  if (s.phase === 'complete' && s.insertion === 'practice') practicePassed = true;
  if (old.phase !== s.phase && s.phase === 'complete' && s.milestone && !['blocked', 'failed_before_delivery', 'posted_unverified'].includes(s.insertion)) {
    toast(`You reached ${Number(s.milestone).toLocaleString()} words`, false, 'milestone');
  }
  if (S.view === 'setup') {
    current?.sync?.();
    footer();
    if (step === 4) say(statusText());
    else if (step === 2 && s.engine === 'failed') say(s.error || 'Download stopped.');
  } else workspaceSnapshot(old, s);
}
async function refreshRuntime() {
  try { applySnapshot(await call('snapshot')); } catch (e) { say(formatError(e)); }
}

// ---------- sounds ----------
function soundTarget(target) {
  const b = target instanceof Element ? target.closest('button') : null;
  return b && !b.disabled && !b.classList.contains('sound-preview') && b.id !== 'record-button' && !(step === 4 && b === next) && !active() && !processing() ? b : null;
}
document.addEventListener('pointerdown', () => void unlockSound(), {passive: true});
document.addEventListener('pointerover', event => {
  const b = soundTarget(event.target);
  if (!b || event.pointerType !== 'mouse' || (event.relatedTarget instanceof Node && b.contains(event.relatedTarget)) || performance.now() - lastHover < 90) return;
  lastHover = performance.now();
  void playSound(hoverCue, {hover: true});
}, {passive: true});
document.addEventListener('click', event => {
  const b = soundTarget(event.target);
  if (b) void playSound(b.closest('.nav,.tabs') || b.hasAttribute('aria-pressed') || b.getAttribute('role') === 'switch' ? 'select' : 'classic');
});
window.addEventListener('focus', () => { if ((S.view === 'setup' && step > 0) || S.view === 'workspace') void refreshPermissions(); });
document.addEventListener('visibilitychange', () => { if (!document.hidden && ((S.view === 'setup' && step > 0) || S.view === 'workspace')) void refreshPermissions(); });

// ---------- boot ----------
for (let i = 0; i < 6; i++) {
  const dot = el('li');
  dot.setAttribute('aria-label', NAMES[i]);
  progress.append(dot);
}
identity = mountAscii($('identity-ascii'), {quiet: [$('identity-copy')]});
document.fonts?.ready.then(() => identity?.relayout());
setSound(S.soundEnabled);
show(0);
if (hasNative) {
  listen('runtime', applySnapshot).then(refreshRuntime).catch(e => say(formatError(e)));
  listen('permissions', applyPermissions).catch(e => console.warn(formatError(e)));
  listen('shortcut-verified', () => { shortcutPassed = true; shortcutArmed = false; if (S.view === 'setup') { say(''); syncAll(); } }).catch(e => say(formatError(e)));
  listen('hotkey', payload => {
    S.hotkey = payload.state;
    S.hotkeyDown = Boolean(payload.down);
    if (S.view === 'setup') current?.sync?.(); else workspaceHotkey();
  }).catch(e => console.warn(formatError(e)));
  call('hands_free').then(v => { S.handsFree = Boolean(v); syncAll(); }).catch(e => console.warn(formatError(e)));
  call('setup_complete').then(done => { if (done) enterWorkspace(); }).catch(e => say(formatError(e)));
  call('sound_enabled').then(value => { S.soundEnabled = value !== false; setSound(S.soundEnabled); if (workspaceVisible()) workspacePermissions(); }).catch(e => console.warn(formatError(e)));
  call('sound_volume').then(v => { S.soundVolume = v; setVolume(v); if (workspaceVisible()) workspacePermissions(); }).catch(e => console.warn(formatError(e)));
  call('asr_language').then(v => { S.asrLanguage = ['en', 'auto', 'hi', 'hinglish'].includes(v) ? v : 'en'; if (workspaceVisible()) workspacePermissions(); }).catch(e => console.warn(formatError(e)));
}
