// Frontend proof for Superflow's web UI in headless Chromium.
//
// Part 1 runs the real page with no native bridge (browser-only smoke).
// Part 2 installs an IPC double for every command and event the UI uses and
// walks setup → dashboard → history → settings, taking screenshots and
// measuring frame timing. The double is not native evidence: it proves the
// frontend contract and rendering only.
//
//   node tests/onboarding.mjs                     (needs `playwright` resolvable)
//   PLAYWRIGHT_PATH=/path/to/playwright/index.mjs node tests/onboarding.mjs
//   PROOF_DIR=.proof/design/shots                 (default)
import assert from 'node:assert/strict';
import {createServer} from 'node:http';
import {readFile, mkdir, writeFile} from 'node:fs/promises';
import {resolve, extname, sep, join} from 'node:path';
import {pathToFileURL} from 'node:url';

const {chromium} = await import(process.env.PLAYWRIGHT_PATH ? pathToFileURL(process.env.PLAYWRIGHT_PATH).href : 'playwright');
const root = resolve('web');
const out = resolve(process.env.PROOF_DIR || '.proof/design/shots');
await mkdir(out, {recursive: true});
const TYPES = {'.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.png': 'image/png', '.woff2': 'font/woff2', '.otf': 'font/otf'};
const server = createServer(async (req, res) => {
  const path = resolve(root, '.' + decodeURIComponent(new URL(req.url, 'http://localhost').pathname).replace(/^\/$/, '/index.html'));
  if (!path.startsWith(root + sep)) { res.writeHead(403).end(); return; }
  try { const body = await readFile(path); res.setHeader('Content-Type', TYPES[extname(path)] || 'application/octet-stream'); res.end(body); }
  catch { res.writeHead(404).end(); }
});
await new Promise(r => server.listen(0, '127.0.0.1', r));
const url = 'http://127.0.0.1:' + server.address().port;

// rAF wrapper: total JS time spent inside animation callbacks, so frame cost
// can be attributed to the page's own drawing rather than the compositor.
const RAF_PROBE = () => {
  const raf = window.requestAnimationFrame.bind(window);
  window.__rafCost = 0;
  window.requestAnimationFrame = cb => raf(t => { const s = performance.now(); try { cb(t); } finally { window.__rafCost += performance.now() - s; } });
  window.__frames = ms => new Promise(done => {
    const stamps = [], cost0 = window.__rafCost;
    const f = now => { stamps.push(now); if (now - stamps[0] < ms) raf(f); else done({stamps, cost: window.__rafCost - cost0}); };
    raf(f);
  });
};
function frameStats({stamps, cost}, label) {
  const gaps = stamps.slice(1).map((t, i) => t - stamps[i]).sort((a, b) => a - b);
  const q = p => gaps[Math.min(gaps.length - 1, Math.floor(p * gaps.length))];
  const dropped = gaps.reduce((n, g) => n + Math.max(0, Math.round(g / 16.667) - 1), 0);
  return {label, frames: gaps.length, seconds: +((stamps.at(-1) - stamps[0]) / 1000).toFixed(2), p50: +q(.5).toFixed(2), p95: +q(.95).toFixed(2), max: +gaps.at(-1).toFixed(2), dropped, jsPerFrameMs: +(cost / gaps.length).toFixed(3)};
}

// The IPC double. Every command and event the UI uses is here; an unknown
// command throws so a renamed IPC fails the run.
const MOCK = () => {
  const handlers = new Map();
  const emit = (name, payload) => { for (const h of handlers.get(name) || []) h({event: name, payload}); };
  let snapshot = {seq: 1, phase: 'idle', engine: 'missing', error: '', level: 0, partial: '', final_text: '', insertion: '', bytes: 0, total: 0, model: ''};
  const update = values => { snapshot = {...snapshot, ...values, seq: snapshot.seq + 1}; emit('runtime', snapshot); };
  const permissions = {microphone: 'notDetermined', accessibility: 'notGranted', inputMonitoring: 'denied'};
  const T = window.__test = {calls: [], rows: [], dictionary: [], copied: [], recovered: [], played: [], measured: 0, emit, update, permissions,
    setup: false, shortcut: false, practice: false, handsFree: false, sound: true, volume: 100,
    requestLatency: {}, hangPermission: null, failPermission: null,
    get snapshot() { return snapshot; }};
  const TOTAL = 661919416 + 529297728 + 2327524;
  let download = 0;
  T.startDownload = () => {
    clearInterval(download);
    let bytes = 0, step = 0;
    update({engine: 'preparing', model: 'Nemotron', bytes: 0, total: TOTAL});
    download = setInterval(() => {
      step++;
      const rate = (92 + 40 * Math.sin(step / 7) + 18 * Math.sin(step * 1.7)) * 1e6;   // 34-150 MB/s, uneven
      bytes = Math.min(TOTAL, bytes + rate * 0.1);
      T.measured = bytes;
      const modelBytes = [661919416, 529297728, 2327524].map(size => Math.floor(size * bytes / TOTAL));
      update({engine: 'preparing', modelBytes, bytes: Math.round(bytes), total: TOTAL});
      if (bytes >= TOTAL) { clearInterval(download); setTimeout(() => update({engine: 'ready', model: '', bytes: TOTAL, total: TOTAL}), 300); }
    }, 100);
  };
  T.pauseDownload = () => clearInterval(download);
  let levelTimer = 0;
  T.speak = on => {
    clearInterval(levelTimer);
    if (!on) return;
    const t0 = performance.now();
    levelTimer = setInterval(() => {
      const t = (performance.now() - t0) / 1000;
      const syllable = Math.max(0, Math.sin(t * 2 * Math.PI * 3.1)) ** 2, phrase = Math.max(0, Math.sin(t * 2 * Math.PI * 0.35));
      update({level: +(0.04 + 0.5 * syllable * phrase).toFixed(3)});
    }, 50);
  };
  // Generic test sentences: never user content.
  const SENTENCES = ['Send the invoice to the design team by Friday.', 'Remind me to water the plants after lunch.', 'The quarterly numbers look better than expected, so let us move the review up a week.',
    'Draft a short reply saying thanks and that I will follow up tomorrow.', 'Add oat milk, lemons and coffee beans to the list.', 'Meeting notes: ship the onboarding polish, then fix the history paging.',
    'Can we move the call to three thirty?', 'Please double check the invoice total before it goes out.'];
  let seed = 7;
  const rand = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  T.populate = (count = 95) => {
    const now = Date.now();
    T.rows.length = 0;
    for (let i = 0; i < count; i++) {
      const hoursAgo = i < 6 ? i * 0.7 + 0.2 : 6 + (i - 6) * 2.6 + rand();
      const text = SENTENCES[i % SENTENCES.length] + (i % 3 === 0 ? ' ' + SENTENCES[(i + 3) % SENTENCES.length] : '');
      const legacy = i > 80;
      const failed = i === 4 || i === 9;
      T.rows.push({id: `00000000-0000-4000-8000-${String(i).padStart(12, '0')}`, started_at: new Date(now - hoursAgo * 3600e3).toISOString(),
        status: failed ? 'failed' : 'complete', raw_text: failed ? '' : text.toLowerCase().replace(/[.,?]/g, ''), final_text: failed ? '' : text,
        insertion_status: legacy ? 'legacy_import' : failed ? (i === 4 ? 'none' : 'uncertain') : i % 5 === 1 ? 'posted_unverified' : i % 7 === 2 ? 'saved' : 'confirmed',
        error: failed ? 'Transcription stopped before finishing.' : '', samples: legacy ? 0 : Math.round(16000 * (2.4 + text.length / 14))});
    }
  };
  const words = r => (r.final_text || r.raw_text).split(/\s+/).filter(w => /[\p{L}\p{N}]/u.test(w)).length;
  function overview(days) {
    const counted = T.rows.filter(r => r.status === 'complete' && !['practice', 'no_speech'].includes(r.insertion_status));
    const since = Date.now() - days * 86400e3;
    return {dictations: counted.length, words: counted.reduce((n, r) => n + words(r), 0), samples: counted.reduce((n, r) => n + r.samples, 0),
      recent: counted.filter(r => Date.parse(r.started_at) >= since).map(r => [r.started_at, words(r), r.samples])};
  }
  // A 16 kHz mono WAV with a speech-like envelope, like `session_audio` returns.
  function wav(samples) {
    const n = Math.min(samples, 16000 * 12), buf = new ArrayBuffer(44 + n * 2), v = new DataView(buf);
    const text = (o, s) => [...s].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0)));
    text(0, 'RIFF'); v.setUint32(4, 36 + n * 2, true); text(8, 'WAVEfmt '); v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true);
    v.setUint32(24, 16000, true); v.setUint32(28, 32000, true); v.setUint16(32, 2, true); v.setUint16(34, 16, true); text(36, 'data'); v.setUint32(40, n * 2, true);
    let s = 3;
    for (let i = 0; i < n; i++) {
      const t = i / 16000, env = Math.max(0, Math.sin(t * 2 * Math.PI * 2.6)) ** 1.5 * (0.35 + 0.65 * Math.abs(Math.sin(t * 0.9)));
      s = (s * 16807) % 2147483647;
      v.setInt16(44 + i * 2, Math.round((s / 2147483647 - 0.5) * 2 * env * 12000 * (0.6 + 0.4 * Math.sin(t * 2 * Math.PI * 180))), true);
    }
    return buf;
  }
  T.titleBar = [];
  window.__TAURI__ = {
    window: {getCurrentWindow: () => ({setTheme: async theme => { T.titleBar.push(theme); }})},
    event: {listen: async (name, handler) => { if (!handlers.has(name)) handlers.set(name, new Set()); handlers.get(name).add(handler); return () => handlers.get(name).delete(handler); }},
    core: {invoke: async (name, args = {}) => {
      T.calls.push([name, args]);
      switch (name) {
        case 'permission_status': return {...permissions};
        case 'watch_permissions': return;
        case 'request_permission':
          if (T.hangPermission === args.permission) return new Promise(() => {});
          if (T.failPermission === args.permission) throw {code: 'permission_request_failed', message: 'Could not request permission.'};
          if (args.permission === 'microphone' && !args.settings) setTimeout(() => { permissions.microphone = 'granted'; emit('permissions', {...permissions}); }, 250);
          if (T.requestLatency[args.permission]) await new Promise(r => setTimeout(r, T.requestLatency[args.permission]));
          return;
        case 'repair_shortcut': return;
        case 'snapshot': return snapshot;
        case 'setup_complete': return T.setup;
        case 'sound_enabled': return T.sound;
        case 'sound_volume': return T.volume;
        case 'set_sound_volume': T.volume = args.volume; return;
        case 'set_sound': T.sound = args.enabled; return;
        case 'asr_language': return 'en';
        case 'set_asr_language': return args.language;
        case 'hands_free': return T.handsFree;
        case 'set_hands_free': T.handsFree = args.enabled; return;
        case 'hotkey_state': return 'idle';
        case 'shortcut_verified': return T.shortcut;
        case 'arm_shortcut': T.shortcut = false; return;
        case 'prepare_models': T.startDownload(); return;
        case 'begin_dictation': update({phase: 'recording', level: .02, partial: '', final_text: '', insertion: ''}); T.speak(true); return;
        case 'end_dictation': T.speak(false); update({phase: 'processing', level: 0}); return;
        case 'finish_setup': if (!T.shortcut || !T.practice || snapshot.engine !== 'ready') throw {code: 'runtime_error', message: 'Setup incomplete'}; T.setup = true; return;
        case 'history': {
          const q = (args.query || '').toLowerCase();
          return T.rows.filter(r => !q || (r.raw_text + ' ' + r.final_text).toLowerCase().includes(q)).slice(args.offset, args.offset + 40);
        }
        case 'overview': return overview(Math.min(31, args.days));
        case 'session_audio': {
          const row = T.rows.find(r => r.id === args.id);
          if (!row || !row.samples) throw {code: 'runtime_error', message: 'No audio was saved for this dictation'};
          return wav(row.samples);
        }
        case 'play_audio': T.played.push(args.id); return;
        case 'copy_text': T.copied.push(args.text); return;
        case 'recover_session': T.recovered.push(args.id); return;
        case 'dictionary': return T.dictionary;
        case 'add_word': T.dictionary.push([args.spoken, args.canonical]); return;
        case 'remove_word': { const i = T.dictionary.findIndex(x => x[0] === args.spoken); if (i >= 0) T.dictionary.splice(i, 1); return; }
        case 'legacy_status': return 'complete';
        default: throw {code: 'unexpected', message: 'Unexpected IPC ' + name};
      }
    }},
  };
};

const shots = [], timings = [];
async function shot(page, name, target) {
  const path = join(out, name + '.png');
  await (target || page).screenshot({path});
  shots.push(name);
}
const settle = page => page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 380)))));
function track(page) {
  const errors = [];
  page.on('pageerror', e => errors.push('pageerror: ' + e.message));
  page.on('console', m => { if (m.type() === 'error') errors.push('console: ' + m.text()); });
  return errors;
}

let browser;
try {
  browser = await chromium.launch({headless: true});

  // ---------- Part 1: no bridge ----------
  {
    const page = await browser.newPage({viewport: {width: 1180, height: 760}, deviceScaleFactor: 2});
    const errors = track(page);
    await page.addInitScript(RAF_PROBE);
    await page.goto(url);
    await page.getByRole('heading', {name: 'Speak. It types.'}).waitFor();
    const classic = await page.evaluate(async () => { const {synth} = await import('./sound.js'); const ctx = new OfflineAudioContext(1, 720, 48000); const s = synth(ctx, 'classic').getChannelData(0); return {length: s.length, first: s[15], half: s[375], last: s.at(-1)}; });
    assert.equal(classic.length, 720);
    assert.ok(Math.abs(classic.first - .4 * (1 - 15 / 720)) < 1e-6 && Math.abs(classic.half - .4 * (1 - 375 / 720)) < 1e-6 && Math.abs(classic.last) < .001);
    const icons = await page.evaluate(async () => { const {glyphs, pixelIcon} = await import('./icons.js'); return Object.entries(glyphs).map(([name, rows]) => ({name, valid: pixelIcon(name).getAttribute('viewBox') === '0 0 16 16' && rows.startsWith('M'), path: pixelIcon(name).querySelector('path').getAttribute('d')})); });
    assert.ok(icons.every(i => i.valid && i.path.length > 0), 'every glyph is a custom 16px stroke icon');
    assert.equal(new Set(icons.map(i => i.path)).size, icons.length, 'glyphs are unique');
    // ASCII field: running, varied, integer-pixel sized.
    await page.waitForFunction(() => document.querySelector('#identity-ascii').dataset.running === 'true');
    assert.match(await page.locator('#identity-ascii').textContent(), /[#%@]/);
    const field = await page.locator('#sky').evaluate(c => {
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data, colors = new Set();
      for (let i = 0; i < d.length; i += 4 * 7) colors.add(d[i] << 16 | d[i + 1] << 8 | d[i + 2]);
      const box = c.getBoundingClientRect();
      return {colors: colors.size, w: c.width, h: c.height, cssW: box.width, cssH: box.height, rendering: getComputedStyle(c).imageRendering};
    });
    assert.ok(field.colors === 5, 'Sky uses five stops: ' + field.colors);
    assert.ok(Number.isInteger(field.cssW) && Number.isInteger(field.cssH), 'Sky canvas sits on whole CSS pixels');
    assert.equal(field.rendering, 'pixelated');
    timings.push({...frameStats(await page.evaluate(() => window.__frames(5000)), 'ASCII identity field (setup, DPR 2)'), canvas: `${field.w}x${field.h}`});
    // Pauses when hidden.
    await page.evaluate(() => { Object.defineProperty(document, 'hidden', {configurable: true, get: () => true}); document.dispatchEvent(new Event('visibilitychange')); });
    assert.equal(await page.locator('#identity-ascii').getAttribute('data-running'), 'false', 'ASCII stops when hidden');
    const idleCost = await page.evaluate(async () => { const c0 = window.__rafCost; await new Promise(r => setTimeout(r, 1000)); return window.__rafCost - c0; });
    assert.ok(idleCost < 1, 'no animation work while hidden: ' + idleCost);
    await page.evaluate(() => { Object.defineProperty(document, 'hidden', {configurable: true, get: () => false}); document.dispatchEvent(new Event('visibilitychange')); });
    assert.equal(await page.locator('#identity-ascii').getAttribute('data-running'), 'true', 'ASCII resumes when visible');
    await page.getByRole('button', {name: 'Get started'}).click();
    await page.getByRole('heading', {name: 'Permissions'}).waitFor();
    assert.equal(await page.getByRole('button', {name: 'Continue'}).isDisabled(), true);
    assert.match(await page.locator('#status').innerText(), /Native permissions require/);
    await page.getByRole('button', {name: 'Back'}).click();
    await page.getByRole('heading', {name: 'Speak. It types.'}).waitFor();
    assert.deepEqual(errors, []);
    await page.close();
  }
  {
    // Reduced motion: one still frame, no loop.
    const page = await browser.newPage({viewport: {width: 1180, height: 760}, reducedMotion: 'reduce'});
    const errors = track(page);
    await page.goto(url);
    await page.getByRole('heading', {name: 'Speak. It types.'}).waitFor();
    await settle(page);
    assert.notEqual(await page.locator('#identity-ascii').getAttribute('data-running'), 'true', 'reduced motion: no ASCII loop');
    assert.match(await page.locator('#identity-ascii').textContent(), /[#%@]/, 'still ASCII frame');
    await shot(page, '00-welcome-reduced-motion');
    assert.deepEqual(errors, []);
    await page.close();
  }

  // ---------- Part 2: IPC double ----------
  const page = await browser.newPage({viewport: {width: 1180, height: 760}, deviceScaleFactor: 2});
  const errors = track(page);
  await page.addInitScript(RAF_PROBE);
  await page.addInitScript(MOCK);
  await page.goto(url);
  await page.getByRole('heading', {name: 'Speak. It types.'}).waitFor();
  await page.evaluate(() => document.fonts.ready);
  // Light is the default even when macOS is dark.
  await page.emulateMedia({colorScheme: 'dark'});
  assert.equal(await page.locator('html').getAttribute('data-sky'), 'day', 'dark macOS does not override the Light default');
  await settle(page);
  await shot(page, '01-welcome');

  // Layout stability: the footer and the stage never move between steps.
  const frame = async () => page.evaluate(() => ['#stage', '.setup-footer', '#next', '.identity'].map(s => { const b = document.querySelector(s).getBoundingClientRect(); return [s, Math.round(b.x), Math.round(b.y), Math.round(b.width), Math.round(b.height)].join(','); }).join(' | '));
  const anchor = await frame();
  const stable = async step => assert.equal(await frame(), anchor, 'layout shift on ' + step);

  // Permissions: push-driven rows.
  await page.getByRole('button', {name: 'Get started'}).click();
  await page.getByRole('heading', {name: 'Permissions'}).waitFor();
  await page.waitForFunction(() => document.querySelector('[data-permission=microphone]')?.dataset.state === 'notDetermined');
  assert.deepEqual((await page.evaluate(() => window.__test.calls.filter(c => c[0] === 'watch_permissions').map(c => c[1].fast))), [true], 'fast native watch while the step is visible');
  await settle(page);
  await stable('permissions');
  await shot(page, '02-permissions');
  // Permission requests: a triple-click while the IPC is in flight coalesces to
  // one call, and once it settles the row shows its retry label again (the grant
  // watch runs in the background; the button is a deliberate retry, not stuck).
  await page.evaluate(() => { window.__test.requestLatency.accessibility = 600; });
  await page.evaluate(() => {
    const b = [...document.querySelectorAll('.permission-action')].find(x => x.getAttribute('aria-label')?.startsWith('Open Settings: Accessibility'));
    b.click(); b.click(); b.click();
  });
  await page.waitForTimeout(200);
  assert.equal(await page.evaluate(() => [...document.querySelectorAll('.permission-action')].find(x => x.getAttribute('aria-label')?.includes('Accessibility'))?.textContent), 'Waiting…', 'in-flight request shows Waiting');
  await page.waitForTimeout(800);
  const axCalls = await page.evaluate(() => window.__test.calls.filter(c => c[0] === 'request_permission' && c[1].permission === 'accessibility'));
  assert.equal(axCalls.length, 1, 'triple click coalesced to one request_permission IPC');
  assert.deepEqual(axCalls[0][1], {permission: 'accessibility', settings: true}, 'notGranted Accessibility opens Settings (explicit prompt path)');
  assert.equal(await page.evaluate(() => [...document.querySelectorAll('.permission-action')].find(x => x.getAttribute('aria-label')?.startsWith('Open Settings: Accessibility'))?.textContent), 'Open Settings', 'settled watch period is a retry, not Waiting');
  await page.evaluate(() => { window.__test.requestLatency.accessibility = 0; });
  // A permission IPC that never settles must not wedge the UI: the button times
  // out, shows why, and a deliberate retry goes through.
  await page.evaluate(() => { window.__test.hangPermission = 'inputMonitoring'; });
  await page.getByRole('button', {name: 'Open Settings: Input monitoring'}).click();
  await page.waitForTimeout(300);
  assert.equal(await page.getByRole('button', {name: /Input monitoring/}).isDisabled(), true, 'hung request disables its row while pending');
  await page.waitForFunction(() => ![...document.querySelectorAll('.permission-action')].find(x => x.getAttribute('aria-label')?.includes('Input monitoring'))?.disabled, null, {timeout: 15000});
  assert.match(await page.locator('.permission-notice').innerText(), /timed out/i, 'hang timeout is reported in the notice');
  await page.evaluate(() => { window.__test.hangPermission = null; });
  const imCallsBefore = await page.evaluate(() => window.__test.calls.filter(c => c[0] === 'request_permission' && c[1].permission === 'inputMonitoring').length);
  await page.getByRole('button', {name: /Input monitoring/}).click();
  await page.waitForTimeout(400);
  assert.equal(await page.evaluate(() => window.__test.calls.filter(c => c[0] === 'request_permission' && c[1].permission === 'inputMonitoring').length), imCallsBefore + 1, 'retry after timeout reaches IPC');
  assert.deepEqual(await page.evaluate(() => window.__test.calls.filter(c => c[0] === 'request_permission' && c[1].permission === 'inputMonitoring').at(-1)[1]), {permission: 'inputMonitoring', settings: true}, 'denied Input Monitoring opens Settings');
  // Allow microphone: the mock grants it 250 ms later via a pushed `permissions` event only.
  await page.getByRole('button', {name: 'Allow: Microphone'}).click();
  assert.deepEqual(await page.evaluate(() => window.__test.calls.filter(c => c[0] === 'request_permission' && c[1].permission === 'microphone').at(-1)[1]), {permission: 'microphone', settings: false}, 'notDetermined microphone uses the system prompt, not Settings');
  const pushLatency = await page.evaluate(() => new Promise(done => {
    const row = document.querySelector('[data-permission=microphone]');
    const t0 = performance.now();
    const check = () => row.dataset.state === 'granted' ? done(performance.now() - t0) : requestAnimationFrame(check);
    check();
  }));
  // Accessibility and Input Monitoring flip in System Settings: the Swift observers push.
  await page.evaluate(() => { const T = window.__test; T.permissions.accessibility = 'granted'; T.emit('permissions', {...T.permissions}); });
  const t0 = Date.now();
  await page.waitForFunction(() => document.querySelector('[data-permission=accessibility]').dataset.state === 'granted');
  const axLatency = Date.now() - t0;
  await page.waitForTimeout(140);
  await shot(page, '03-permissions-partial');
  await page.evaluate(() => { const T = window.__test; T.permissions.inputMonitoring = 'granted'; T.emit('permissions', {...T.permissions}); });
  await page.waitForFunction(() => document.querySelectorAll('.permission-row[data-state=granted]').length === 3);
  assert.equal(await page.getByRole('button', {name: 'Continue'}).isDisabled(), false);
  await settle(page);
  await stable('permissions granted');
  await shot(page, '04-permissions-granted');

  // Models.
  await page.getByRole('button', {name: 'Continue'}).click();
  await page.getByRole('heading', {name: 'Local models'}).waitFor();
  assert.deepEqual((await page.evaluate(() => window.__test.calls.filter(c => c[0] === 'watch_permissions').map(c => c[1].fast))), [true, false], 'fast watch stops after the step');
  await settle(page);
  await stable('models');
  await shot(page, '05-models-missing');
  assert.equal(await page.locator('.model-logo img').count(), 2);
  assert.ok(await page.locator('.model-logo img').evaluateAll(imgs => imgs.every(i => i.complete && i.naturalWidth === 24)), 'pixel logos load (24-cell bitmaps)');
  await page.getByRole('button', {name: 'Download models'}).click();
  // Watch the bar for 5 s: never ahead of the measured bytes, never backwards.
  const progress = await page.evaluate(() => new Promise(done => {
    const bar = document.querySelector('.models-bar');
    const raf = requestAnimationFrame;
    let last = 0, ahead = 0, backwards = 0, samples = 0;
    const t0 = performance.now(), stamps = [], cost0 = window.__rafCost;
    const f = now => {
      stamps.push(now);
      const shown = Number(bar.getAttribute('aria-valuenow') || 0);
      const measured = Math.floor(window.__test.measured / (661919416 + 529297728 + 2327524) * 100);
      if (shown > measured) ahead++;
      if (shown < last) backwards++;
      last = shown; samples++;
      if (now - t0 < 5000) raf(f); else done({ahead, backwards, samples, last, stamps, cost: window.__rafCost - cost0});
    };
    raf(f);
  }));
  assert.equal(progress.ahead, 0, 'progress never ahead of measured bytes');
  assert.equal(progress.backwards, 0, 'progress never moves backwards');
  timings.push({...frameStats(progress, 'Model download bar (live, DPR 2)'), samples: progress.samples, aheadOfMeasured: progress.ahead, backwards: progress.backwards, percentAt5s: progress.last});
  await page.evaluate(() => window.__test.pauseDownload());
  await page.waitForTimeout(450);
  await stable('models downloading');
  await shot(page, '06-models-downloading');
  await page.evaluate(() => window.__test.update({engine: 'failed', error: 'Network unavailable'}));
  await page.getByRole('button', {name: 'Try again'}).waitFor();
  await page.evaluate(() => window.__test.update({engine: 'preparing', bytes: 0, error: ''}));
  await page.waitForFunction(() => document.querySelector('.models-bar').getAttribute('aria-valuenow') === '0');
  await page.evaluate(() => window.__test.update({engine: 'ready', bytes: 1193544668, total: 1193544668, model: ''}));
  await page.getByRole('button', {name: 'Continue'}).waitFor();
  await settle(page);
  await shot(page, '07-models-ready');
  assert.equal(await page.locator('.model-card[data-state=done]').count(), 3);

  // Shortcut.
  await page.getByRole('button', {name: 'Continue'}).click();
  await page.getByRole('heading', {name: 'Your shortcut'}).waitFor();
  await settle(page);
  await stable('shortcut');
  await shot(page, '08-shortcut');
  await page.getByRole('button', {name: 'Test shortcut'}).click();
  await page.getByRole('button', {name: 'Waiting for shortcut…'}).waitFor();
  await page.evaluate(() => window.__test.emit('hotkey', {state: 'hold', down: true}));
  await page.waitForFunction(() => document.querySelector('.keycaps.large').dataset.down === 'true');
  await page.waitForTimeout(120);
  await shot(page, '09-shortcut-pressed');
  await page.evaluate(() => { window.__test.emit('hotkey', {state: 'idle', down: false}); window.__test.shortcut = true; window.__test.emit('shortcut-verified', true); });
  await page.getByRole('switch', {name: 'Hands-free dictation'}).click();
  await page.waitForFunction(() => document.querySelector('[role=switch]').getAttribute('aria-checked') === 'true');
  assert.equal(await page.evaluate(() => window.__test.handsFree), true, 'hands-free persisted through set_hands_free');
  await settle(page);
  await shot(page, '10-shortcut-verified');

  // Practice with a live meter.
  await page.getByRole('button', {name: 'Continue'}).click();
  await page.getByRole('heading', {name: 'Try dictation'}).waitFor();
  await settle(page);
  await stable('practice');
  await shot(page, '11-practice');
  await page.getByRole('button', {name: 'Start'}).click();
  await page.getByRole('button', {name: 'Stop'}).waitFor();
  timings.push(frameStats(await page.evaluate(() => window.__frames(5000)), 'Practice waveform + ASCII (recording, DPR 2)'));
  await page.evaluate(() => window.__test.update({partial: 'Send the invoice to the design team'}));
  await page.waitForTimeout(60);
  await shot(page, '12-practice-recording');
  await page.getByRole('button', {name: 'Stop'}).click();
  await page.evaluate(() => { const T = window.__test; T.practice = true; T.update({phase: 'complete', final_text: 'Send the invoice to the design team by Friday.', partial: '', insertion: 'practice', level: 0}); });
  await page.getByRole('button', {name: 'Continue'}).waitFor();
  await settle(page);
  await shot(page, '13-practice-done');

  // Ready.
  await page.getByRole('button', {name: 'Continue'}).click();
  await page.getByRole('heading', {name: 'Ready to flow.'}).waitFor();
  await settle(page);
  await stable('ready');
  await shot(page, '14-ready');
  assert.equal(await page.locator('.summary-row[data-ok=true]').count(), 4);

  // Back/forward keeps the layout fixed too.
  await page.getByRole('button', {name: 'Back'}).click();
  await page.getByRole('heading', {name: 'Try dictation'}).waitFor();
  await stable('back');
  await page.getByRole('button', {name: 'Continue'}).click();
  await page.getByRole('button', {name: 'Open Superflow'}).click();

  // Dashboard, empty.
  await page.getByRole('heading', {name: 'Dashboard'}).waitFor();
  await page.getByText('Start your first dictation here').waitFor();
  assert.equal(await page.locator('#today-words').innerText(), '0');
  assert.equal(await page.locator('#all-time').innerText(), 'Nothing dictated yet');
  await settle(page);
  await shot(page, '15-dashboard-empty');

  // Dashboard, populated: numbers must equal what the store returns.
  await page.evaluate(() => { window.__test.populate(95); window.__test.update({phase: 'recording'}); window.__test.update({phase: 'complete', insertion: 'confirmed', final_text: ''}); });
  await page.locator('#latest-card .audio-preview').waitFor();
  const expected = await page.evaluate(async () => {
    const o = await window.__TAURI__.core.invoke('overview', {days: 8});
    const key = d => `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`, today = key(new Date());
    const rows = o.recent.filter(r => key(new Date(r[0])) === today);
    return {words: rows.reduce((n, r) => n + r[1], 0), count: rows.length, total: o.words, dictations: o.dictations};
  });
  assert.equal(await page.locator('#today-words').innerText(), expected.words.toLocaleString('en-US'));
  assert.match(await page.locator('#today-detail').innerText(), new RegExp(`^${expected.count} dictations`));
  assert.equal(await page.locator('#all-time').innerText(), `${expected.total.toLocaleString('en-US')} words across ${expected.dictations} dictations`);
  await page.waitForFunction(() => document.querySelector('#latest-card .audio-preview').dataset.state === 'idle');
  await settle(page);
  await shot(page, '16-dashboard');
  await page.locator('#latest-card').getByRole('button', {name: 'Play recording'}).click();
  await page.waitForFunction(() => document.querySelector('#latest-card .audio-preview').dataset.state === 'playing');
  timings.push(frameStats(await page.evaluate(() => window.__frames(5000)), 'Audio preview playhead (dashboard, DPR 2)'));
  await shot(page, '17-dashboard-playing');
  await page.locator('#latest-card').getByRole('button', {name: 'Pause recording'}).click();
  await page.locator('#latest-card').getByRole('button', {name: 'Copy'}).click();
  assert.equal(await page.evaluate(() => window.__test.copied.at(-1)), await page.evaluate(() => window.__test.rows[0].final_text));

  // Hands-free latched session shows its mode.
  await page.evaluate(() => { const T = window.__test; T.emit('hotkey', {state: 'handsFree', down: false}); T.update({phase: 'recording', level: .2, partial: 'Remind me to', insertion: ''}); T.speak(true); });
  await page.getByText('Hands-free · ⌃ ⌥ Space to stop · Esc to cancel').waitFor();
  assert.match(await page.locator('.sidebar-state').innerText(), /hands-free/);
  await page.waitForTimeout(600);
  await shot(page, '18-dashboard-hands-free');
  const retained = await page.locator('#live-text .w').first().elementHandle();
  await page.evaluate(() => window.__test.update({partial: 'Remind me to um water the plants'}));
  await page.waitForFunction(() => document.querySelector('#live-text').textContent.includes('um water'));
  await page.evaluate(() => window.__test.update({partial: 'Remind me to water the plants'}));
  await page.waitForFunction(() => document.querySelector('#live-text').textContent === 'Remind me to water the plants');
  assert.ok(await retained.evaluate(node => node.isConnected), 'unchanged words retain their nodes');
  await page.evaluate(() => window.__test.update({partial: 'dictation '.repeat(1000)}));
  await page.waitForFunction(() => document.querySelector('#live-text').textContent.length === 10000);
  assert.ok(await page.locator('#live-text .w').count() <= 40, 'bounded animated words');
  await page.evaluate(() => { const T = window.__test; T.speak(false); T.emit('hotkey', {state: 'idle', down: false}); T.update({phase: 'complete', level: 0, partial: '', final_text: 'Remind me to water the plants.', insertion: 'confirmed'}); });

  await page.evaluate(() => {
    const T = window.__test;
    T.emit('hotkey', {state: 'handsFree', down: false});
    T.update({phase: 'recording', partial: 'Discard me'});
    T.emit('hotkey', {state: 'idle', down: false});
    T.update({phase: 'idle', partial: '', level: 0});
  });
  assert.equal(await page.locator('#live-text').textContent(), '');
  assert.equal(await page.locator('#live-card').getAttribute('data-live'), 'false');

  // History.
  await page.getByRole('button', {name: 'History', exact: true}).click();
  await page.getByRole('heading', {name: 'History'}).waitFor();
  await page.waitForFunction(() => document.querySelectorAll('.history-row').length === 40);
  assert.ok(await page.locator('.day-head h2', {hasText: 'Today'}).count() === 1);
  await settle(page);
  await shot(page, '19-history');
  // Paging: scrolling to the end loads the next pages, then says it is the end.
  for (let i = 0; i < 4; i++) { await page.locator('#page').evaluate(p => p.scrollTo(0, p.scrollHeight)); await page.waitForTimeout(250); }
  await page.waitForFunction(() => document.querySelectorAll('.history-row').length === 95);
  await page.getByText('End of history · 95 dictations').waitFor();
  assert.equal(new Set(await page.locator('.history-row').evaluateAll(rows => rows.map(r => r.dataset.id))).size, 95, 'no duplicate rows across pages');
  await shot(page, '20-history-end');
  // Search.
  await page.keyboard.press('Meta+f');
  assert.equal(await page.evaluate(() => document.activeElement.id), 'history-search', '⌘F focuses search');
  await page.keyboard.type('invoice');
  await page.waitForFunction(() => document.querySelector('#search-count').textContent.includes('match'));
  const matches = await page.evaluate(() => window.__test.rows.filter(r => (r.raw_text + ' ' + r.final_text).toLowerCase().includes('invoice')).length);
  await page.waitForFunction(n => document.querySelectorAll('.history-row').length === Math.min(40, n), matches);
  await settle(page);
  await shot(page, '21-history-search');
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => document.querySelectorAll('.history-row').length === 40);
  await page.fill('#history-search', 'अ'.repeat(100));
  await page.waitForTimeout(300);
  assert.equal(await page.inputValue('#history-search'), 'अ'.repeat(85), 'history queries fit 256 UTF-8 bytes');
  await page.fill('#history-search', 'zzzz-nothing');
  await page.getByText('Nothing matches').waitFor();
  await shot(page, '22-history-no-match');
  await page.getByRole('button', {name: 'Clear search', exact: true}).last().click();
  await page.waitForFunction(() => document.querySelectorAll('.history-row').length === 40);
  // Keyboard: ↓ from search into the list, Enter expands, audio preview loads.
  await page.focus('#history-search');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  const second = await page.evaluate(() => window.__test.rows[1]);
  await page.locator(`.entry[data-id="${second.id}"] .audio-preview[data-state=idle]`).waitFor();
  const range = page.locator(`.entry[data-id="${second.id}"] [role=slider]`);
  await range.focus();
  for (let i = 0; i < 300; i++) await range.press('ArrowRight');
  assert.equal(await range.getAttribute('aria-valuenow'), '300', 'keyboard scrubbing');
  await page.locator(`.entry[data-id="${second.id}"]`).getByRole('button', {name: 'Play recording'}).click();
  await page.waitForFunction(id => document.querySelector(`.entry[data-id="${id}"] .audio-preview`).dataset.state === 'playing', second.id);
  await page.waitForTimeout(700);
  await shot(page, '23-history-expanded-playing');
  await page.locator(`.entry[data-id="${second.id}"]`).getByRole('button', {name: 'Pause recording'}).click();
  assert.ok(Number(await range.getAttribute('aria-valuenow')) > 300, 'playback continued from the scrub position');
  await page.locator(`.entry[data-id="${second.id}"]`).getByRole('button', {name: 'Show original'}).click();
  assert.equal(await page.locator(`.entry[data-id="${second.id}"] .transcript`).innerText(), second.raw_text);
  await page.locator(`.entry[data-id="${second.id}"] .history-row`).focus();
  await page.keyboard.press('Meta+c');
  assert.equal(await page.evaluate(() => window.__test.copied.at(-1)), second.final_text, '⌘C copies the focused entry');
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => !document.querySelector('.entry-detail'));
  // Recover only where storage allows it (failed, no text, insertion none).
  const failed = await page.evaluate(() => window.__test.rows.filter(r => r.status === 'failed').map(r => [r.id, r.insertion_status]));
  for (const [id, insertion] of failed) {
    await page.locator(`.entry[data-id="${id}"] .history-row`).click();
    await page.locator(`.entry[data-id="${id}"] .entry-detail`).waitFor();
    assert.equal(await page.locator(`.entry[data-id="${id}"]`).getByRole('button', {name: 'Recover'}).count(), insertion === 'none' ? 1 : 0, 'recover visibility for ' + insertion);
    if (insertion === 'none') {
      await shot(page, '24-history-failed-recoverable');
      await page.locator(`.entry[data-id="${id}"]`).getByRole('button', {name: 'Recover'}).click();
      assert.deepEqual(await page.evaluate(() => window.__test.recovered), [id]);
    }
  }
  // Legacy rows have no audio: no preview, no fake duration.
  for (let i = 0; i < 2; i++) { await page.locator('#page').evaluate(p => p.scrollTo(0, p.scrollHeight)); await page.waitForTimeout(250); }
  const legacy = await page.evaluate(() => window.__test.rows.find(r => r.insertion_status === 'legacy_import').id);
  await page.locator(`.entry[data-id="${legacy}"] .history-row`).click();
  await page.locator(`.entry[data-id="${legacy}"] .entry-detail`).waitFor();
  assert.equal(await page.locator(`.entry[data-id="${legacy}"] .audio-preview`).count(), 0);
  assert.equal(await page.locator(`.entry[data-id="${legacy}"] .row-len`).innerText(), '');
  assert.equal(await page.evaluate(() => window.__test.played.length), 0, 'every preview used session_audio, no fallback');

  // Settings.
  await page.getByRole('button', {name: 'Settings', exact: true}).click();
  await page.getByRole('heading', {name: 'Settings'}).waitFor();
  await page.waitForFunction(() => document.querySelectorAll('.settings-group .permission-row[data-state=granted]').length === 3);
  assert.equal(await page.getByRole('switch', {name: 'Hands-free dictation'}).getAttribute('aria-checked'), 'true');
  await settle(page);
  await shot(page, '25-settings-general');
  // Theme: first group, keyboard operable, persisted, told to the title bar, repainted at once.
  assert.equal(await page.locator('.settings-group h2').first().innerText(), 'Appearance');
  const themes = page.getByRole('radiogroup', {name: 'Theme'});
  const sky = () => page.locator('html').getAttribute('data-sky');
  const zenith = () => page.locator('#sky').evaluate(c => [...c.getContext('2d').getImageData(0, 0, 1, 1).data].slice(0, 3));
  assert.equal(await themes.getByRole('radio', {name: 'Light', exact: true}).getAttribute('aria-checked'), 'true');
  const dayZenith = await zenith();
  await themes.getByRole('radio', {name: 'Light', exact: true}).focus();
  await page.keyboard.press('ArrowRight');
  assert.equal(await sky(), 'night');
  assert.ok(await themes.getByRole('radio', {name: 'Dark', exact: true}).evaluate(e => document.activeElement === e && e.getAttribute('aria-checked') === 'true'));
  assert.notDeepEqual(await zenith(), dayZenith, 'the sky repaints with the theme');
  assert.equal(await page.evaluate(() => localStorage.getItem('superflow.theme')), 'dark');
  assert.equal(await page.evaluate(() => window.__test.titleBar.at(-1)), 'dark');
  await settle(page);
  await shot(page, '25b-settings-dark');
  await page.keyboard.press('ArrowRight');
  assert.equal(await page.evaluate(() => window.__test.titleBar.at(-1)), null, 'Match macOS hands the title bar back');
  await page.emulateMedia({colorScheme: 'light'});
  await page.waitForFunction(() => document.documentElement.dataset.sky === 'day');
  await page.emulateMedia({colorScheme: 'dark'});
  await page.waitForFunction(() => document.documentElement.dataset.sky === 'night');
  // A saved theme is in place before the app modules run.
  {
    const saved = await browser.newPage();
    await saved.addInitScript(MOCK);
    await saved.addInitScript(() => localStorage.setItem('superflow.theme', 'dark'));
    await saved.route('**/onboarding.js', r => r.abort());
    await saved.goto(url);
    assert.equal(await saved.locator('html').getAttribute('data-sky'), 'night', 'no flash of Light');
    await saved.close();
  }
  await page.evaluate(() => localStorage.setItem('superflow.theme', 'system'));
  await page.locator('#page').evaluate(p => p.scrollTo(0, p.scrollHeight));
  await settle(page);
  await shot(page, '26-settings-general-sound');
  assert.equal(await page.getByRole('button', {name: /Preview .* sound/}).count(), 5);
  const picker = page.getByRole('combobox', {name: /Hover sound:/});
  await picker.press('ArrowDown');
  await page.locator('.frost').waitFor();
  await page.keyboard.press('End');
  await page.keyboard.press('Escape');
  assert.ok(await picker.evaluate(node => document.activeElement === node), 'Esc restores the trigger');
  await page.locator('.frost').waitFor({state: 'detached'});
  await picker.click();
  await page.getByRole('option', {name: 'Mechanical', exact: true}).click();
  assert.equal(await page.evaluate(() => localStorage.getItem('superflow.hoverCue')), 'mech');
  const volume = page.getByRole('slider', {name: 'Interface volume'});
  await volume.focus(); await volume.press('Home'); await volume.press('ArrowRight');
  assert.equal(await volume.getAttribute('aria-valuenow'), '1');
  await page.getByRole('tab', {name: 'Engine'}).click();
  await page.getByText('Nemotron Speech · Silero v5 · OpenWhispr').waitFor();
  await settle(page);
  await shot(page, '27-settings-engine');
  await page.getByRole('tab', {name: 'Dictionary'}).click();
  await page.getByRole('textbox', {name: 'Spoken phrase'}).fill('super flow');
  await page.getByRole('textbox', {name: 'Preferred spelling'}).fill('Superflow');
  await page.getByRole('button', {name: 'Add', exact: true}).click();
  await page.locator('#dictionary').getByText('super flow', {exact: true}).waitFor();
  await settle(page);
  await shot(page, '28-settings-dictionary');
  await page.getByRole('button', {name: 'Remove super flow'}).click();
  await page.getByText('No custom terms yet.').waitFor();

  // Milestone toast.
  await page.evaluate(() => { window.__test.update({phase: 'recording'}); window.__test.update({phase: 'complete', milestone: 1000, insertion: 'saved', level: 0}); });
  await page.getByText('You reached 1,000 words', {exact: true}).waitFor();
  assert.equal(await page.locator('#toast svg[data-glyph=milestone]').count(), 1);

  // Narrow: no horizontal overflow.
  await page.setViewportSize({width: 600, height: 760});
  await page.emulateMedia({colorScheme:'dark'});
  await page.getByRole('button',{name:'Menu',exact:true}).click();
  await page.getByRole('button', {name: 'Dashboard', exact: true}).click();
  await settle(page);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'narrow workspace does not overflow');
  await shot(page, '29-dashboard-narrow');
  for (const width of [1440, 1024, 390]) {
    await page.setViewportSize({width, height: 844});
    for (const colorScheme of ['light', 'dark']) {
      await page.emulateMedia({colorScheme});
      await settle(page);
      const layout = await page.evaluate(() => {
        const sheets = [...document.querySelectorAll('.glass')].filter(e => e.offsetWidth);
        const text = [...document.querySelectorAll('body *')].filter(e => e.offsetWidth && [...e.childNodes].some(c => c.nodeType === 3 && c.data.trim()));
        return {
          weights: [...new Set(text.map(e => getComputedStyle(e).fontWeight))].sort(),
          nested: sheets.some(e => e.querySelector('.glass')),
          count: sheets.length,
          overflow: document.body.scrollWidth - innerWidth,
          scheme: getComputedStyle(document.documentElement).colorScheme,
        };
      });
      assert.equal(layout.scheme, colorScheme);
      assert.equal(layout.nested, false);
      assert.ok(layout.count > 0 && layout.count <= 8);
      assert.deepEqual(layout.weights, ['400', '450']);
      assert.equal(layout.overflow, 0);
    }
  }
  assert.equal(await page.locator('html').evaluate(e => getComputedStyle(e).colorScheme), 'dark');
  assert.deepEqual(errors, []);
  await page.close();

  // Models step when the engine is already installed (returning user).
  {
    const ready = await browser.newPage({viewport: {width: 1180, height: 760}, deviceScaleFactor: 2});
    const readyErrors = track(ready);
    await ready.addInitScript(MOCK);
    await ready.addInitScript(() => { window.__test.update({engine: 'ready', bytes: 1193544668, total: 1193544668}); Object.assign(window.__test.permissions, {microphone: 'granted', accessibility: 'granted', inputMonitoring: 'granted'}); });
    await ready.goto(url);
    await ready.getByRole('button', {name: 'Get started'}).click();
    await ready.getByRole('button', {name: 'Continue'}).click();
    await ready.getByRole('heading', {name: 'Local models'}).waitFor();
    await settle(ready);
    assert.equal(await ready.locator('.models-bar').getAttribute('aria-valuenow'), '100');
    assert.equal(await ready.locator('.model-card[data-state=done]').count(), 3);
    await shot(ready, '30-models-already-installed');
    await ready.setViewportSize({width: 600, height: 900});
    await settle(ready);
    assert.ok(await ready.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'narrow setup does not overflow');
    await shot(ready, '31-models-narrow');
    assert.deepEqual(readyErrors, []);
    await ready.close();
  }

  const report = {when: new Date().toISOString(), chromium: browser.version(), viewport: '1180x760 @2x', pushLatencyMs: {microphoneRequestToRow: +pushLatency.toFixed(1), accessibilityEventToRow: axLatency}, timings, screenshots: shots};
  await writeFile(join(out, 'report.json'), JSON.stringify(report, null, 2));
  console.table(timings.map(({label, frames, p50, p95, max, dropped, jsPerFrameMs}) => ({label, frames, p50, p95, max, dropped, jsPerFrameMs})));
  console.log(`permissions push → row: mic ${pushLatency.toFixed(1)} ms after grant request (250 ms simulated TCC delay), accessibility ${axLatency} ms`);
  console.log(`${shots.length} screenshots in ${out}`);
  console.log('PASS: browser smoke, reduced motion, full setup, dashboard, history paging/search/audio/recover, settings (IPC double, not native evidence)');
} finally {
  await browser?.close();
  server.close();
}
