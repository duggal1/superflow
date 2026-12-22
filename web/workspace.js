// Workspace: Dashboard, History, Settings. Every number shown comes from the
// SQLite store via `overview`/`history`; nothing is estimated or invented.
import {mountAscii} from './ascii.js';
import {meter} from './waveform.js';
import {pixelIcon} from './icons.js';
import {scrubber, picker} from './controls.js';
import {playSound, setSound, setVolume} from './sound.js';
import {audioPreview, stopAllAudio} from './audio.js';
import {S, $, active, processing, call, el, btn, keycaps, toast, statusText, formatError, wordCount, formatDuration, hasNative} from './core.js';

const PAGE_SIZE = 40;
let ctx = null;               // callbacks from onboarding.js
let page = 'Dashboard', settingsTab = 'General';
let sidebarField = null, liveMeter = null, previews = [];
let overview = null, historyRows = [], historyQuery = '', historyDone = false, historyLoading = false, historyGen = 0;
let expandedId = null, focusId = null, observer = null;
let permissionSync = null, handsSync = null, soundSync = null, languageSync = null;

export const workspaceVisible = () => S.view === 'workspace' && !$('workspace').hidden;

// ---------- formatting ----------
const dayKey = date => `${date.getFullYear()}-${date.getMonth()}-${date.getDate()}`;
function dayLabel(date) {
  const today = new Date();
  const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
  if (dayKey(date) === dayKey(today)) return 'Today';
  if (dayKey(date) === dayKey(yesterday)) return 'Yesterday';
  return date.toLocaleDateString(undefined, {weekday: 'short', month: 'short', day: 'numeric', year: date.getFullYear() === today.getFullYear() ? undefined : 'numeric'});
}
const timeLabel = date => date.toLocaleTimeString(undefined, {hour: 'numeric', minute: '2-digit'});
const seconds = item => Number(item.samples || 0) / 16000;
const textOf = item => item.final_text || item.raw_text || '';
const hasAudio = item => item.insertion_status !== 'legacy_import' && Number(item.samples) > 0;
const recoverable = item => ['failed', 'interrupted'].includes(item.status) && !item.final_text && item.insertion_status === 'none';
function outcome(item) {
  const map = {
    confirmed: ['Inserted', 'ok'], posted_unverified: ['Pasted · unverified', 'warn'], blocked: ['Not inserted', 'warn'],
    failed_before_delivery: ['Not inserted', 'warn'], uncertain: ['Delivery uncertain', 'warn'], saved: ['Saved here', 'plain'],
    recovered: ['Recovered', 'plain'], legacy_import: ['Imported', 'plain'],
  };
  if (map[item.insertion_status]) return map[item.insertion_status];
  if (item.status === 'failed') return ['Failed', 'bad'];
  if (item.status === 'interrupted') return ['Interrupted', 'bad'];
  return [item.status, 'plain'];
}
const plural = (n, word) => `${n.toLocaleString()} ${word}${n === 1 ? '' : 's'}`;

// ---------- shell ----------
export function openWorkspace(callbacks) {
  ctx = callbacks;
  const root = $('workspace');
  root.hidden = false;
  root.replaceChildren();
  const sidebar = el('aside', '', 'sidebar');
  const field = el('canvas', '', 'ascii');
  field.setAttribute('aria-hidden', 'true');
  const brand = el('div', '', 'sidebar-brand');
  const logo = el('img');
  logo.src = './assets/brand/pixel-wink.svg';
  logo.alt = '';
  brand.append(logo, el('span', 'Superflow', 'sidebar-name'));
  const nav = el('nav', '', 'nav');
  nav.setAttribute('aria-label', 'Workspace');
  for (const name of ['Dashboard', 'History', 'Settings']) {
    const item = btn(name, () => navigate(name), 'nav-item');
    item.dataset.page = name;
    item.prepend(pixelIcon(name));
    nav.append(item);
  }
  const foot = el('div', '', 'sidebar-foot');
  foot.id = 'sidebar-foot';
  sidebar.append(field, brand, nav, foot);
  const main = el('section', '', 'page');
  main.id = 'page';
  root.append(sidebar, main);
  sidebarField = mountAscii(field, {wink: false, intensity: 0.9, quiet: [nav, foot, brand]});
  document.addEventListener('keydown', onKey);
  renderPage();
  workspaceHotkey();
}
function syncSidebar() {
  const foot = $('sidebar-foot');
  if (!foot) return;
  const mic = S.permissions.microphone;
  const ready = S.runtime.engine === 'ready' && mic === 'granted';
  const label = active() ? (S.hotkey === 'handsFree' ? 'Listening · hands-free' : 'Listening') : processing() ? 'Transcribing' : ready ? 'Ready' : mic && mic !== 'granted' ? 'Microphone off' : S.runtime.engine !== 'ready' ? 'Models not ready' : 'Ready';
  const tone = active() ? 'live' : ready || processing() ? 'ok' : 'off';
  const state = el('div', '', 'sidebar-state');
  state.dataset.tone = tone;
  state.append(el('span', '', 'state-dot'), el('span', label));
  const shortcut = el('div', '', 'sidebar-shortcut');
  shortcut.append(keycaps('small'), el('span', S.handsFree ? 'hold or double-press' : 'hold to talk', 'sidebar-mode'));
  foot.replaceChildren(state, shortcut);
}
function navigate(name) {
  if (page === name) return;
  page = name;
  expandedId = null;
  focusId = null;
  historyQuery = '';
  renderPage();
  $('page').scrollTop = 0;
}
function teardownPage() {
  liveMeter?.destroy();
  liveMeter = null;
  for (const p of previews) p.destroy();
  previews = [];
  observer?.disconnect();
  observer = null;
  permissionSync = handsSync = soundSync = languageSync = null;
  stopAllAudio();
}
function pageHead(title, subtitle, aside) {
  const head = el('header', '', 'page-head');
  const copy = el('div', '', 'page-title');
  copy.append(el('h1', title));
  const subtitleNode = el('p', subtitle, 'page-subtitle');
  subtitleNode.id = 'page-subtitle';
  copy.append(subtitleNode);
  head.append(copy);
  if (aside) head.append(aside);
  return head;
}
function renderPage() {
  teardownPage();
  const main = $('page');
  if (!main) return;
  for (const item of document.querySelectorAll('.nav-item')) {
    if (item.dataset.page === page) item.setAttribute('aria-current', 'page'); else item.removeAttribute('aria-current');
  }
  main.dataset.page = page.toLowerCase();
  main.replaceChildren();
  if (page === 'Dashboard') renderDashboard(main);
  if (page === 'History') renderHistory(main);
  if (page === 'Settings') renderSettings(main);
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
    main.animate([{opacity: 0, transform: 'translateY(6px)'}, {opacity: 1, transform: 'none'}], {duration: 260, easing: 'cubic-bezier(.16,1,.3,1)'});
  }
  syncSidebar();
}

// ---------- dashboard ----------
function card(className, label, aside) {
  const node = el('section', '', 'card ' + className);
  if (label) {
    const head = el('div', '', 'card-head');
    head.append(el('h2', label, 'group-label'));
    if (aside) head.append(aside);
    node.append(head);
  }
  return node;
}
function renderDashboard(main) {
  const date = new Date().toLocaleDateString(undefined, {weekday: 'long', month: 'long', day: 'numeric'});
  const record = btn('', () => void ctx.record(), 'primary record');
  record.id = 'record-button';
  main.append(pageHead('Dashboard', date, record));

  const usage = card('usage');
  const today = el('div', '', 'usage-today');
  today.append(el('h2', 'Today', 'group-label'));
  const figure = el('div', '', 'metric');
  figure.append(el('span', '—', 'metric-value'), el('span', 'words', 'metric-unit'));
  figure.firstChild.id = 'today-words';
  const todayDetail = el('p', '', 'usage-detail');
  todayDetail.id = 'today-detail';
  const allTime = el('p', '', 'usage-total');
  allTime.id = 'all-time';
  today.append(figure, todayDetail, allTime);
  const week = el('div', '', 'usage-week');
  const weekHead = el('div', '', 'card-head');
  const weekTotal = el('span', '', 'card-aside');
  weekTotal.id = 'week-total';
  weekHead.append(el('h2', 'Last 7 days', 'group-label'), weekTotal);
  const chart = el('canvas', '', 'week-chart');
  chart.id = 'week-chart';
  chart.setAttribute('role', 'img');
  const labels = el('div', '', 'week-labels');
  labels.id = 'week-labels';
  week.append(weekHead, chart, labels);
  usage.append(today, week);

  const live = card('live');
  const liveHead = el('div', '', 'live-head');
  const liveStatus = el('p', '', 'live-status');
  liveStatus.id = 'live-status';
  const mode = el('span', '', 'mode-chip');
  mode.id = 'mode-chip';
  liveHead.append(liveStatus, mode);
  liveMeter = meter();
  liveMeter.canvas.classList.add('live-meter');
  const liveText = el('p', '', 'live-text');
  liveText.id = 'live-text';
  // The meter only takes space while a session is live; idle is one calm line.
  const liveBody = el('div', '', 'live-body');
  const liveInner = el('div', '', 'live-inner');
  liveInner.append(liveMeter.canvas, liveText);
  liveBody.append(liveInner);
  live.id = 'live-card';
  live.append(liveHead, liveBody);

  const latest = card('latest', 'Latest dictation');
  latest.id = 'latest-card';
  const recent = card('recent', 'Recent', btn('Open history', () => navigate('History'), 'ghost small'));
  const recentList = el('div', '', 'recent-list');
  recentList.id = 'recent-list';
  recent.append(recentList);
  main.append(usage, live, latest, recent);
  syncLive();
  void loadDashboard();
}
async function loadDashboard() {
  try {
    const [o, rows] = await Promise.all([call('overview', {days: 8}), call('history', {offset: 0, query: ''})]);
    if (page !== 'Dashboard') return;
    overview = o;
    paintUsage();
    paintLatest(rows);
  } catch (e) {
    const latest = $('latest-card');
    if (latest) latest.append(el('p', formatError(e), 'empty'), btn('Try again', () => renderPage()));
  }
}
function paintUsage() {
  const o = overview;
  if (!o || !$('today-words')) return;
  const days = [];
  const now = new Date();
  for (let i = 6; i >= 0; i--) {
    const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() - i);
    days.push({date: d, key: dayKey(d), words: 0, count: 0, samples: 0});
  }
  const byKey = new Map(days.map(d => [d.key, d]));
  for (const [started, words, samples] of o.recent) {
    const bucket = byKey.get(dayKey(new Date(started)));
    if (bucket) { bucket.words += words; bucket.count += 1; bucket.samples += samples; }
  }
  const today = days[6];
  $('today-words').textContent = today.words.toLocaleString();
  $('today-detail').textContent = today.count
    ? `${plural(today.count, 'dictation')}${today.samples ? ` · ${formatDuration(today.samples / 16000)} of audio` : ''}`
    : 'No dictations yet today';
  $('all-time').textContent = o.dictations ? `${plural(o.words, 'word')} across ${plural(o.dictations, 'dictation')}` : 'Nothing dictated yet';
  const weekWords = days.reduce((sum, d) => sum + d.words, 0);
  $('week-total').textContent = `${weekWords.toLocaleString()} words`;
  const labels = $('week-labels');
  labels.replaceChildren(...days.map((d, i) => {
    const label = el('span', d.date.toLocaleDateString(undefined, {weekday: 'narrow'}));
    if (i === 6) label.dataset.today = 'true';
    label.title = `${dayLabel(d.date)}: ${d.words} words`;
    return label;
  }));
  const chart = $('week-chart');
  chart.setAttribute('aria-label', 'Words per day, last 7 days: ' + days.map(d => `${dayLabel(d.date)} ${d.words}`).join(', '));
  drawWeek(chart, days);
  new ResizeObserver(() => drawWeek(chart, days)).observe(chart);
}
function drawWeek(canvas, days) {
  if (!canvas.isConnected) return;
  const dpr = Math.max(1, Math.round(devicePixelRatio || 1));
  const box = canvas.getBoundingClientRect();
  const w = Math.round(box.width * dpr), h = Math.round(box.height * dpr);
  if (!w || !h) return;
  canvas.width = w; canvas.height = h;
  const g = canvas.getContext('2d');
  const step = 3 * dpr, cell = 2 * dpr, gap = 8 * dpr;
  const rows = Math.floor((h + dpr) / step);
  const slot = Math.floor((w - gap * 6) / 7);
  const colW = Math.min(slot, (Math.floor(40 / 3) * 3 - 1) * dpr);   // at most 13 cells wide
  const peak = Math.max(1, ...days.map(d => d.words));
  days.forEach((d, i) => {
    const filled = d.words ? Math.max(1, Math.round(d.words / peak * rows)) : 0;
    const x0 = i * (slot + gap) + Math.floor((slot - colW) / 2 / dpr) * dpr;
    for (let r = 0; r < rows; r++) {
      g.fillStyle = r < filled ? (i === 6 ? '#3b82f6' : '#2563eb') : '#1a1a1a';
      const y = h - (r + 1) * step + dpr;
      for (let x = 0; x + cell <= colW; x += step) g.fillRect(x0 + x, y, cell, cell);
    }
  });
}
function paintLatest(rows) {
  const latest = $('latest-card');
  if (!latest) return;
  for (const p of previews) p.destroy();
  previews = [];
  latest.querySelectorAll(':scope > :not(.card-head)').forEach(n => n.remove());
  const item = rows[0];
  if (!item) {
    latest.append(el('p', 'No dictations yet. Hold ⌃ ⌥ Space in any app, or press Record.', 'empty'));
  } else {
    const when = new Date(item.started_at);
    const meta = el('span', `${dayLabel(when)}, ${timeLabel(when)}`, 'card-aside');
    latest.querySelector('.card-head').append(meta);
    const text = el('p', textOf(item) || 'No transcript.', 'latest-text');
    latest.append(text);
    if (hasAudio(item)) {
      const preview = audioPreview({id: item.id, seconds: seconds(item), call, onError: e => toast(formatError(e), true)});
      previews.push(preview);
      latest.append(preview.root);
      void preview.load();
    }
    const foot = el('div', '', 'latest-foot');
    const [label, tone] = outcome(item);
    const status = el('span', label, 'outcome');
    status.dataset.tone = tone;
    const facts = el('span', [plural(wordCount(textOf(item)), 'word'), hasAudio(item) ? formatDuration(seconds(item)) : ''].filter(Boolean).join(' · '), 'card-aside');
    const actions = el('div', '', 'actions-row');
    if (textOf(item)) actions.append(iconButton('copy', 'Copy', () => copy(textOf(item))));
    actions.append(btn('Show in history', () => { expandedId = item.id; focusId = item.id; page = 'History'; renderPage(); }, 'ghost small'));
    foot.append(actions, status, facts);
    latest.append(foot);
  }
  const list = $('recent-list');
  if (!list) return;
  const rest = rows.slice(1, 6);
  list.replaceChildren(...(rest.length ? rest.map(item => {
    const row = btn('', () => { expandedId = item.id; focusId = item.id; page = 'History'; renderPage(); }, 'recent-row');
    const when = new Date(item.started_at);
    const [label, tone] = outcome(item);
    const dot = el('span', '', 'dot');
    dot.dataset.tone = tone;
    dot.title = label;
    row.append(el('span', dayKey(when) === dayKey(new Date()) ? timeLabel(when) : when.toLocaleDateString(undefined, {month: 'short', day: 'numeric'}), 'row-time'), dot,
      el('span', textOf(item).replace(/\s+/g, ' ') || 'No transcript', 'row-text'), el('span', hasAudio(item) ? formatDuration(seconds(item)) : '', 'row-len'));
    row.setAttribute('aria-label', `${dayLabel(when)} ${timeLabel(when)}, ${label}: ${textOf(item).slice(0, 80)}`);
    return row;
  }) : [el('p', rows.length ? 'Only one dictation so far.' : 'Your recent dictations land here.', 'empty small')]));
}
function syncLive() {
  const status = $('live-status');
  const live = active() || processing();
  const card = $('live-card');
  if (card) card.dataset.live = String(live);
  if (status) {
    const failed = S.runtime.phase === 'failed' && S.runtime.error;
    const text = live || failed ? statusText() : S.runtime.engine === 'ready' ? 'Ready to dictate' : statusText();
    if (status.textContent !== text) status.textContent = text;
    status.dataset.tone = live ? 'live' : failed ? 'bad' : S.runtime.engine === 'ready' ? 'ok' : 'off';
  }
  liveMeter?.set(active() ? S.runtime.level : 0);
  const text = $('live-text');
  if (text) {
    const value = S.runtime.insertion === 'practice' ? '' : active() || processing() ? (S.runtime.partial || S.runtime.final_text || '') : '';
    text.textContent = value;
    text.hidden = !value;
  }
  const mode = $('mode-chip');
  if (mode) {
    const latched = S.hotkey === 'handsFree' && active();
    mode.replaceChildren(pixelIcon(latched || (S.handsFree && !active()) ? 'handsFree' : 'hold'),
      document.createTextNode(active() ? (latched ? 'Hands-free · ⌃ ⌥ Space to stop · Esc to cancel' : S.hotkey === 'hold' ? 'Hold · release to stop' : 'Recording here') : S.handsFree ? 'Hold ⌃ ⌥ Space · double-press for hands-free' : 'Hold ⌃ ⌥ Space to talk'));
    mode.dataset.live = String(active());
  }
  const rec = $('record-button');
  if (rec) {
    const label = active() ? 'Stop' : processing() ? 'Transcribing…' : 'Record here';
    if (rec.dataset.label !== label) {
      rec.dataset.label = label;
      rec.replaceChildren(pixelIcon(active() ? 'stop' : 'microphone'), document.createTextNode(label));
    }
    rec.disabled = processing() || S.runtime.engine !== 'ready';
    rec.dataset.recording = String(active());
  }
}

// ---------- history ----------
function renderHistory(main) {
  const hint = el('span', '⌘F to search', 'card-aside');
  main.append(pageHead('History', overview ? `${plural(overview.dictations, 'dictation')} · ${plural(overview.words, 'word')}` : ' ', hint));
  const bar = el('div', '', 'search');
  const glyph = pixelIcon('search');
  const input = el('input');
  input.type = 'search';
  input.id = 'history-search';
  input.maxLength = 256;
  input.placeholder = 'Search transcripts';
  input.setAttribute('aria-label', 'Search transcripts');
  input.value = historyQuery;
  const clear = btn('', () => { input.value = ''; setQuery(''); input.focus(); }, 'search-clear');
  clear.setAttribute('aria-label', 'Clear search');
  clear.append(pixelIcon('close'));
  clear.hidden = !historyQuery;
  const count = el('span', '', 'search-count');
  count.id = 'search-count';
  count.setAttribute('aria-live', 'polite');
  bar.append(glyph, input, clear, count);
  let timer = 0;
  const encoder = new TextEncoder();
  const queryBytes = new Uint8Array(256);
  input.addEventListener('input', () => {
    const {read} = encoder.encodeInto(input.value, queryBytes);
    if (read < input.value.length) input.value = input.value.slice(0, read);
    clear.hidden = !input.value;
    clearTimeout(timer);
    timer = setTimeout(() => setQuery(input.value), 160);
  });
  input.addEventListener('keydown', event => {
    if (event.key === 'Escape' && input.value) { event.preventDefault(); input.value = ''; setQuery(''); }
    if (event.key === 'ArrowDown' || event.key === 'Enter') { event.preventDefault(); document.querySelector('.history-row')?.focus(); }
  });
  const list = el('div', '', 'history');
  list.id = 'history-list';
  list.setAttribute('aria-label', 'Dictations');
  list.addEventListener('keydown', onListKey);
  const more = el('div', '', 'history-more');
  more.id = 'history-more';
  main.append(bar, list, more);
  historyRows = [];
  historyDone = false;
  void loadHistory(true);
  if (!overview) call('overview', {days: 8}).then(o => { overview = o; const s = $('page-subtitle'); if (s && page === 'History') s.textContent = `${plural(o.dictations, 'dictation')} · ${plural(o.words, 'word')}`; }).catch(() => {});
}
function setQuery(value) {
  const clear = document.querySelector('.search-clear');
  if (clear) clear.hidden = !value;
  if (value === historyQuery) return;
  historyQuery = value;
  expandedId = null;
  focusId = null;
  void loadHistory(true);
}
async function loadHistory(reset = false) {
  if (historyLoading && !reset) return;
  const token = ++historyGen;
  historyLoading = true;
  const list = $('history-list');
  if (reset) { historyRows = []; historyDone = false; if (list && !list.childElementCount) list.replaceChildren(el('p', 'Loading…', 'empty')); }
  paintMore();
  try {
    const rows = await call('history', {offset: historyRows.length, query: historyQuery});
    if (token !== historyGen || page !== 'History') return;
    const seen = new Set(historyRows.map(r => r.id));
    historyRows = historyRows.concat(rows.filter(r => !seen.has(r.id)));
    historyDone = rows.length < PAGE_SIZE;
    paintHistory();
  } catch (e) {
    if (token === historyGen && list) list.replaceChildren(el('p', formatError(e), 'empty'), btn('Try again', () => void loadHistory(true)));
  } finally {
    if (token === historyGen) { historyLoading = false; paintMore(); }
  }
}
function paintMore() {
  const more = $('history-more');
  if (!more) return;
  const count = $('search-count');
  if (count) count.textContent = historyQuery ? (historyLoading && !historyRows.length ? '' : `${historyRows.length}${historyDone ? '' : '+'} ${historyRows.length === 1 && historyDone ? 'match' : 'matches'}`) : '';
  if (!historyRows.length) { more.replaceChildren(); return; }
  if (historyDone) more.replaceChildren(el('span', historyRows.length > 6 ? `End of history · ${plural(historyRows.length, 'dictation')}` : '', 'end-note'));
  else {
    const load = btn(historyLoading ? 'Loading…' : 'Load older', () => void loadHistory(), 'ghost small');
    load.disabled = historyLoading;
    more.replaceChildren(load);
    observer?.disconnect();
    observer = new IntersectionObserver(entries => { if (entries.some(e => e.isIntersecting) && !historyLoading && !historyDone) void loadHistory(); }, {root: $('page'), rootMargin: '240px'});
    observer.observe(more);
  }
}
function paintHistory() {
  const list = $('history-list');
  if (!list) return;
  for (const p of previews) p.destroy();
  previews = [];
  if (!historyRows.length) {
    const empty = el('div', '', 'empty-state');
    empty.append(pixelIcon(historyQuery ? 'search' : 'History'), el('p', historyQuery ? `Nothing matches “${historyQuery}”.` : 'No dictations yet. Hold ⌃ ⌥ Space in any app to make one.'));
    if (historyQuery) empty.append(btn('Clear search', () => { const input = $('history-search'); input.value = ''; setQuery(''); input.focus(); }, 'ghost small'));
    list.replaceChildren(empty);
    return;
  }
  const groups = new Map();
  for (const item of historyRows) {
    const date = new Date(item.started_at);
    const key = dayKey(date);
    if (!groups.has(key)) groups.set(key, {date, items: []});
    groups.get(key).items.push(item);
  }
  const nodes = [];
  for (const {date, items} of groups.values()) {
    const group = el('section', '', 'day');
    const head = el('header', '', 'day-head');
    head.append(el('h2', dayLabel(date)), el('span', plural(items.reduce((sum, i) => sum + wordCount(textOf(i)), 0), 'word')));
    group.append(head);
    const rows = el('div', '', 'day-rows');
    for (const item of items) rows.append(historyItem(item));
    group.append(rows);
    nodes.push(group);
  }
  list.replaceChildren(...nodes);
  const target = focusId && list.querySelector(`.history-row[data-id="${focusId}"]`);
  if (target) { target.focus({preventScroll: true}); target.scrollIntoView({block: 'center'}); focusId = null; }
}
function historyItem(item) {
  const wrap = el('article', '', 'entry');
  wrap.dataset.id = item.id;
  const open = item.id === expandedId;
  wrap.dataset.open = String(open);
  const when = new Date(item.started_at);
  const [label, tone] = outcome(item);
  const row = btn('', () => toggle(item.id), 'history-row');
  row.dataset.id = item.id;
  row.setAttribute('aria-expanded', String(open));
  row.setAttribute('aria-controls', 'detail-' + item.id);
  const dot = el('span', '', 'dot');
  dot.dataset.tone = tone;
  const text = textOf(item).replace(/\s+/g, ' ').trim();
  const rowText = el('span', '', 'row-text');
  rowText.dataset.closed = text || (item.error ? 'No transcript · ' + item.error : 'No transcript');
  rowText.dataset.open = when.toLocaleString(undefined, {weekday: 'short', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit'});
  rowText.textContent = open ? rowText.dataset.open : rowText.dataset.closed;
  row.append(el('span', timeLabel(when), 'row-time'), dot, rowText,
    el('span', hasAudio(item) ? formatDuration(seconds(item)) : '', 'row-len'), pixelIcon('chevron'));
  row.setAttribute('aria-label', `${timeLabel(when)}, ${label}. ${text.slice(0, 120)}`);
  wrap.append(row);
  if (open) wrap.append(historyDetail(item));
  return wrap;
}
function toggle(id) {
  expandedId = expandedId === id ? null : id;
  const list = $('history-list');
  for (const p of previews) p.destroy();
  previews = [];
  for (const entry of list.querySelectorAll('.entry')) {
    const item = historyRows.find(r => r.id === entry.dataset.id);
    const open = entry.dataset.id === expandedId;
    if ((entry.dataset.open === 'true') === open) continue;
    entry.dataset.open = String(open);
    entry.querySelector('.history-row').setAttribute('aria-expanded', String(open));
    const rowText = entry.querySelector('.row-text');
    rowText.textContent = open ? rowText.dataset.open : rowText.dataset.closed;
    entry.querySelector('.entry-detail')?.remove();
    if (open && item) {
      const detail = historyDetail(item);
      entry.append(detail);
      if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
        detail.animate([{opacity: 0, transform: 'translateY(-4px)'}, {opacity: 1, transform: 'none'}], {duration: 220, easing: 'cubic-bezier(.16,1,.3,1)'});
      }
    }
  }
}
function historyDetail(item) {
  const detail = el('div', '', 'entry-detail');
  detail.id = 'detail-' + item.id;
  const transcript = el('p', textOf(item) || 'No transcript was produced.', 'transcript');
  detail.append(transcript);
  if (hasAudio(item)) {
    const preview = audioPreview({id: item.id, seconds: seconds(item), call, onError: e => toast(formatError(e), true)});
    previews.push(preview);
    detail.append(preview.root);
    void preview.load();
  }
  if (item.error) detail.append(el('p', item.error, 'entry-error'));
  const foot = el('div', '', 'entry-foot');
  const actions = el('div', '', 'actions-row');
  if (textOf(item)) actions.append(iconButton('copy', 'Copy', () => copy(textOf(item))));
  if (item.final_text && item.raw_text && item.final_text !== item.raw_text) {
    let raw = false;
    const swap = btn('Show original', () => {
      raw = !raw;
      transcript.textContent = raw ? item.raw_text : item.final_text;
      transcript.dataset.raw = String(raw);
      swap.textContent = raw ? 'Show cleaned' : 'Show original';
      swap.setAttribute('aria-pressed', String(raw));
    }, 'ghost small');
    swap.setAttribute('aria-pressed', 'false');
    actions.append(swap);
  }
  if (recoverable(item)) {
    actions.append(iconButton('recover', 'Recover', async () => {
      try { await call('recover_session', {id: item.id}); toast('Recovering from saved audio'); }
      catch (e) { toast(formatError(e), true); }
    }));
  }
  const [label, tone] = outcome(item);
  const status = el('span', label, 'outcome');
  status.dataset.tone = tone;
  const facts = el('span', [plural(wordCount(textOf(item)), 'word'), hasAudio(item) ? formatDuration(seconds(item)) : ''].filter(Boolean).join(' · '), 'card-aside');
  foot.append(actions, status, facts);
  detail.append(foot);
  return detail;
}
function onListKey(event) {
  const rows = [...document.querySelectorAll('.history-row')];
  const index = rows.indexOf(document.activeElement);
  if (index < 0) return;
  let target = -1;
  if (event.key === 'ArrowDown') target = Math.min(rows.length - 1, index + 1);
  if (event.key === 'ArrowUp') target = index - 1;
  if (event.key === 'Home') target = 0;
  if (event.key === 'End') target = rows.length - 1;
  if (event.key === 'ArrowUp' && index === 0) { event.preventDefault(); $('history-search')?.focus(); return; }
  if (target >= 0) { event.preventDefault(); rows[target].focus(); rows[target].scrollIntoView({block: 'nearest'}); return; }
  if (event.key === 'Escape' && expandedId) { event.preventDefault(); toggle(expandedId); return; }
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'c' && !getSelection()?.toString()) {
    const item = historyRows.find(r => r.id === rows[index].dataset.id);
    if (item && textOf(item)) { event.preventDefault(); void copy(textOf(item)); }
  }
}
function onKey(event) {
  if (S.view !== 'workspace') return;
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'f') {
    event.preventDefault();
    if (page !== 'History') navigate('History');
    $('history-search')?.focus();
  }
}

// ---------- shared ----------
function iconButton(glyph, label, action) {
  const b = btn(label, action, 'ghost small');
  b.prepend(pixelIcon(glyph));
  return b;
}
async function copy(text) {
  try { await call('copy_text', {text}); toast('Copied'); } catch (e) { toast(formatError(e), true); }
}

// ---------- settings ----------
function group(title, ...children) {
  const section = el('section', '', 'card settings-group');
  section.append(el('h2', title, 'group-label'), ...children);
  return section;
}
function renderSettings(main) {
  main.append(pageHead('Settings', 'Everything here is stored on this Mac.'));
  const tabs = el('div', '', 'tabs');
  tabs.setAttribute('role', 'tablist');
  tabs.setAttribute('aria-label', 'Settings sections');
  for (const name of ['General', 'Engine', 'Dictionary']) {
    const tab = btn(name, () => { if (settingsTab !== name) { settingsTab = name; renderPage(); document.querySelector('.tabs [aria-selected=true]')?.focus(); } }, 'tab');
    tab.setAttribute('role', 'tab');
    tab.setAttribute('aria-selected', String(settingsTab === name));
    tabs.append(tab);
  }
  main.append(tabs);
  if (settingsTab === 'General') {
    const permissions = ctx.permissionRows();
    permissionSync = permissions.sync;
    main.append(group('Permissions', permissions.node));
    ctx.setPermissionWatch(true);
    const hands = ctx.handsFreeRow();
    handsSync = hands.sync;
    const shortcut = el('div', '', 'setting-row');
    shortcut.append(el('span', 'Shortcut', 'setting-name'), keycaps());
    const languageRow = el('div', '', 'setting-row');
    const options = [{id: 'en', label: 'English'}];
    if (S.runtime.multilingual || S.asrLanguage !== 'en') {
      options.push({id: 'auto', label: 'Auto-detect'}, {id: 'hi', label: 'Hindi'}, {id: 'hinglish', label: 'Hinglish'});
    }
    const languagePicker = picker({label: 'Dictation language', value: S.asrLanguage, options, onChange: async id => {
      try { S.asrLanguage = await call('set_asr_language', {language: id}); }
      catch (e) { toast(formatError(e), true); }
    }});
    languageRow.append(el('span', 'Dictation language', 'setting-name'), languagePicker);
    languageSync = () => { /* picker reflects S.asrLanguage at render; boot load precedes Settings */ };
    main.append(group('Dictation', shortcut, hands.node, languageRow));
    main.append(soundGroup());
    void ctx.refreshPermissions();
  } else ctx.setPermissionWatch(false);
  if (settingsTab === 'Engine') {
    const engine = el('div', '', 'setting-row');
    const label = el('span', '', 'setting-value');
    label.id = 'settings-engine';
    const prepare = btn('Install models', async () => { try { await call('prepare_models'); } catch (e) { toast(formatError(e), true); } }, 'ghost small');
    prepare.id = 'settings-prepare';
    engine.append(el('span', 'Local models', 'setting-name'), label, prepare);
    const legacy = el('div', '', 'setting-row');
    const legacyValue = el('span', 'Checking…', 'setting-value');
    legacy.append(el('span', 'Superflow 2 history', 'setting-name'), legacyValue);
    call('legacy_status').then(v => { legacyValue.textContent = ({complete: 'Imported', failed: 'Import failed · originals untouched', not_found: 'None found'})[v] || v; })
      .catch(e => { legacyValue.textContent = formatError(e); });
    main.append(group('Local engine', engine, legacy));
    syncEngine();
  }
  if (settingsTab === 'Dictionary') {
    const form = el('form', '', 'field-row');
    const spoken = el('input'), canonical = el('input');
    spoken.placeholder = 'When I say…';
    canonical.placeholder = 'Write it as…';
    spoken.required = canonical.required = true;
    spoken.maxLength = canonical.maxLength = 128;
    spoken.setAttribute('aria-label', 'Spoken phrase');
    canonical.setAttribute('aria-label', 'Preferred spelling');
    const add = el('button', 'Add', 'primary small');
    add.type = 'submit';
    form.append(spoken, canonical, add);
    const list = el('div', '', 'dictionary');
    list.id = 'dictionary';
    form.addEventListener('submit', async event => {
      event.preventDefault();
      add.disabled = true;
      try { await call('add_word', {spoken: spoken.value, canonical: canonical.value}); form.reset(); await loadDictionary(); toast('Term saved'); spoken.focus(); }
      catch (e) { toast(formatError(e), true); }
      finally { add.disabled = false; }
    });
    main.append(group('Dictionary', el('p', 'Spellings Superflow should always use.', 'group-note'), form, list));
    void loadDictionary();
  }
}
function soundGroup() {
  const toggleRow = el('div', '', 'setting-row');
  const sound = btn('', async () => {
    try {
      const value = !S.soundEnabled;
      await call('set_sound', {enabled: value});
      S.soundEnabled = value;
      setSound(value);
      sync();
      if (value) void playSound('classic');
    } catch (e) { toast(formatError(e), true); }
  }, 'pixel-switch');
  sound.setAttribute('role', 'switch');
  sound.setAttribute('aria-label', 'Interface sounds');
  sound.append(el('span', '', 'pixel-switch-knob'));
  toggleRow.append(el('span', 'Interface sounds', 'setting-name'), sound);
  let saved = S.soundVolume, writing = false, wanted = null;
  async function save() {
    if (writing) return;
    writing = true;
    try {
      while (wanted) {
        const {v, paint} = wanted;
        wanted = null;
        try { await call('set_sound_volume', {volume: v}); saved = v; }
        catch (e) { if (!wanted) { S.soundVolume = saved; setVolume(saved); paint(saved); } toast(formatError(e), true); }
      }
    } finally { writing = false; }
  }
  const volume = scrubber({label: 'Interface volume', value: S.soundVolume, onInput: v => { S.soundVolume = v; setVolume(v); }, onCommit: (v, paint) => { wanted = {v, paint}; void save(); }});
  const nudge = delta => { const v = Math.max(0, Math.min(100, S.soundVolume + delta)); S.soundVolume = v; setVolume(v); volume.paint(v); wanted = {v, paint: volume.paint}; void save(); };
  const down = btn('−', () => nudge(-10), 'volume-step');
  down.setAttribute('aria-label', 'Volume down');
  const up = btn('+', () => nudge(10), 'volume-step');
  up.setAttribute('aria-label', 'Volume up');
  const control = volume.root.querySelector('.pixel-scrub-control');
  control.classList.add('with-steps');
  control.prepend(down);
  control.append(up);
  const stepper = volume.root;
  const hoverRow = el('div', '', 'setting-row');
  hoverRow.append(el('span', 'Hover sound', 'setting-name'), picker({label: 'Hover sound', value: ctx.getHoverCue(), options: [{id: 'classic', label: 'Classic'}, {id: 'mech', label: 'Mechanical'}], onChange: id => { ctx.setHoverCue(id); void playSound(id, {preview: true, hover: true}); }}));
  const previewsRow = el('div', '', 'sound-previews');
  for (const [id, label] of [['classic', 'Click'], ['select', 'Select'], ['mech', 'Mechanical'], ['done', 'Done'], ['needs', 'Needs you']]) {
    const b = btn(label, async () => {
      if (active() || processing()) { toast('Finish recording to preview sounds'); return; }
      b.disabled = true;
      try { await playSound(id, {preview: true}); } catch (e) { toast(formatError(e), true); } finally { b.disabled = false; }
    }, 'ghost small sound-preview');
    b.prepend(pixelIcon('play'));
    b.setAttribute('aria-label', `Preview ${label.toLowerCase()} sound`);
    previewsRow.append(b);
  }
  const sync = () => {
    sound.setAttribute('aria-checked', String(S.soundEnabled));
    if (Number(volume.input.value) !== S.soundVolume && !writing) volume.paint(S.soundVolume);
  };
  soundSync = sync;
  sync();
  const section = group('Sound', toggleRow, stepper, hoverRow, previewsRow);
  section.classList.add('sound-settings');
  return section;
}
function syncEngine() {
  const label = $('settings-engine'), prepare = $('settings-prepare');
  const s = S.runtime;
  if (label) label.textContent = s.engine === 'ready' ? (S.asrLanguage === 'en' ? 'Nemotron Speech · Silero v5 · OpenWhispr' : 'Nemotron 3.5 · Silero v5 · No English editing') : s.engine === 'preparing' ? `${s.model || 'Preparing'}${s.total ? ` · ${Math.floor(s.bytes / s.total * 100)}%` : ''}` : s.engine === 'failed' ? (s.error || 'Install failed') : 'Not installed';
  if (prepare) prepare.hidden = ['ready', 'preparing'].includes(s.engine);
}
async function loadDictionary() {
  try {
    const rows = await call('dictionary');
    const list = $('dictionary');
    if (!list) return;
    list.replaceChildren(...(rows.length ? rows.map(([spoken, canonical]) => {
      const row = el('div', '', 'dictionary-row');
      const remove = btn('Remove', async () => { try { await call('remove_word', {spoken}); await loadDictionary(); } catch (e) { toast(formatError(e), true); } }, 'ghost small');
      remove.setAttribute('aria-label', `Remove ${spoken}`);
      row.append(el('span', spoken, 'dictionary-spoken'), pixelIcon('chevron'), el('span', canonical, 'dictionary-canonical'), remove);
      return row;
    }) : [el('p', 'No custom terms yet.', 'empty small')]));
  } catch (e) { toast(formatError(e), true); }
}

// ---------- events from onboarding.js ----------
export function workspaceSnapshot(old, s) {
  syncLive();
  syncSidebar();
  syncEngine();
  const cancelled = s.phase === 'idle' && ['starting', 'recording'].includes(old.phase);
  if (cancelled || (old.phase !== s.phase && ['complete', 'failed'].includes(s.phase))) {
    overview = null;
    if (page === 'Dashboard') void loadDashboard();
    if (page === 'History') { call('overview', {days: 8}).then(o => { overview = o; }).catch(() => {}); void loadHistory(true); }
  }
}
export function workspacePermissions() {
  permissionSync?.();
  handsSync?.();
  soundSync?.();
  languageSync?.();
  syncSidebar();
  syncLive();
}
export function workspaceHotkey() {
  syncLive();
  syncSidebar();
}
