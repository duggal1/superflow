<!-- INIT-RULES:START — do not remove this marker. Managed by `init rules`. -->
> [!IMPORTANT]
> **Before doing anything else, read all files in full, and stay aligned with them for the entire task:**
> - `rules.yaml`
> - `git.yaml`
> - `testing.yaml`
> - `tone.md`
>
> **`git.yaml` applies to every task. No exceptions.**
>
> **`testing.yaml` applies to every task that tests, verifies, measures, debugs, or rates work. No exceptions when testing is involved. `tone.md` applies to every user-facing report, every time.** Show proof for every claim and every rating change (e.g. 5/10 -> 9/10). No proof, no numbers: say NOT VERIFIED, never invent. Rate honestly and brutally for what the work is worth — extremely hyper-alert brutal taste and judgment, no inflation, no softening.
>
> **`rules.yaml` applies in full to real, complex work:** features, architecture, database/migrations, security, performance, infrastructure, hard debugging, cross-system changes, anything where testing is core. Mandatory there. No skipping.
>
> **Tiny low-risk edits** (typos, copy, trivial styling, small front-end tweaks, small code edits): use `rules.yaml` `quick` mode only: inspect → edit → verify → completion_audit. Skip the plan, tests_first, and independent_review.
>
> **Design / redesign tasks only:** read and follow `DESIGN-RULES.md`, `DESIGN.md` and `TASTE.md` in full before any UI work. `DESIGN.md` wins on tokens / type / color / radii / shadows / bans; `TASTE.md` governs everything above the skin (voice, content, order, spacing, motion, deletion); `DESIGN-RULES.md` governs the process. Keep them current: on design tasks, edit these files in place as decisions change. Do not touch them on non-design tasks unless asked.
<!-- INIT-RULES:END -->

# Superflow — architecture & codebase map

Last verified against the working tree (live Tauri app + untracked experiments). Line refs are to the current files; trust the named function over the number if they drift.

## 1. What this is

Superflow is a macOS-only, local-first dictation app: hold `Ctrl+Option+Space` in any app, speak, release, and cleaned text is pasted into the previously focused field. Capture, ASR, semantic cleanup, history, and settings all run on-device (CPU inference, SQLite); the only network use is the one-time pinned model download. The live product is the **Tauri 2 app** (`src-tauri/` + `web/`); `macos/` is a parallel SwiftUI prototype and `OLD-SUPERFLOW/` is the archived previous implementation (see §11).

## 2. Repo layout

```
.                            live Tauri app lives at repo root (no workspace manifest)
├── src-tauri/               Rust backend + Swift bridge (the shipping app)
│   ├── src/                 11 Rust modules (see §4) + vocab.json (terminology catalog)
│   ├── native/Permissions.swift   ONLY live Swift file; compiled to a static lib by build.rs
│   ├── tests/model_acceptance.rs  downloads real pinned models, runs ASR+S1 end-to-end
│   ├── capabilities/default.json  single window "main", core:default only
│   ├── tauri.conf.json      window, identifier com.duggal.superflow, CSP, bundle
│   ├── Info.plist           NSMicrophoneUsageDescription only
│   ├── build.rs             compiles Permissions.swift via xcrun swiftc, links frameworks
│   ├── icons/ gen/schemas/  app icons; generated Tauri schemas (do not edit)
│   └── Cargo.toml/Cargo.lock
├── web/                     frontendDist for Tauri — vanilla ES modules, no bundler
│   ├── index.html           the ONE Tauri window; loads style.css + onboarding.js
│   ├── onboarding.js        6-step setup, shared event subscriptions and workspace boot
│   ├── style.css (1777 lines), waveform.js, download.js, ascii.js, sound.js,
│   │   controls.js (scrubber+picker), icons.js (9×9 pixel glyphs)
│   ├── sounds/*.wav         interface cues; ⇒ also embedded into Rust for notch feedback
│   ├── cursors/*.svg, assets/{brand,fonts}   custom cursors, wink brand, Instrument Sans + Serif Vinci
│   ├── cursor-studio.html, diether.html       standalone design labs, no IPC (§11)
├── macos/                   EXPERIMENTAL SwiftUI prototype (untracked) — not built by Tauri
│   ├── Superflow.xcodeproj  bundle com.superflow.desktop, macOS 15.0, Swift 5.0
│   ├── Superflow/{App,Views,Design,Models,Services,Render,Resources,Support}
│   │   App/SuperflowApp.swift, Views (Shell/Dashboard/History/Settings/Onboarding/…),
│   │   Design tokens/controls, Models/{Store,Dictation,AppSettings}, Render Metal+Shaders.metal
│   └── Support/Info.plist
├── tests/
│   ├── onboarding.mjs       Playwright browser test (CI "browser" job needs this + screenshots)
│   └── core/                standalone Rust crate (superflow-core-tests) mirroring storage/normalization logic
├── OLD-SUPERFLOW/           legacy Superflow 2 archive (own README/architecture/docs) — IGNORE
├── .github/workflows/validate.yml   browser / core / native CI jobs (§9)
└── DESIGN.md, COMPLETION.md, MACOS-UI-VS-CUSTOM-UI.md   design + release contract (read, don't duplicate)
```

Live-vs-experimental verdict: `src-tauri/` + `web/index.html` subtree is production. `macos/` is a demo-data SwiftUI UI study (`Models/Dictation.swift:43 DemoData`, `Models/Store.swift` seeds from `DemoData.make()` + bundled demo `.m4a` clips) with **no Rust/model linkage** — do not wire features there expecting them to ship. `web/cursor-studio.html` / `web/diether.html` are self-contained visual experiments (own inline CSS, no `__TAURI__` calls). `OLD-SUPERFLOW/` is reference only.

## 3. Tech stack (versions from manifests)

| Layer | Choice |
|---|---|
| Backend | Rust edition 2024, Tauri 2 (`macos-private-api`), serde 1, uuid 1 (v4) |
| Audio in | `cpal 0.15.3` + `crossbeam-queue 0.3` (bounded ring) |
| Storage | `rusqlite 0.32` bundled SQLite, WAL + `synchronous=FULL` |
| Download | `reqwest 0.12` blocking+rustls, `tar 0.4` + `bzip2 0.5`, `sha2 0.10` verification |
| ASR | `sherpa-onnx =2.0.3` (pinned) — Nemotron streaming transducer INT8 (see §4) |
| Cleanup LLM | `llama-cpp-2 =0.1.161` (pinned) — S1-mini GGUF, CPU-only (`local` layers = 0 GPU) |
| Regex/text | `regex 1`, `chrono 0.4` (clock only) |
| Swift bridge | single-file `native/Permissions.swift` → static lib via `xcrun swiftc` in `build.rs`, target `*-apple-macos13.0`; links AppKit, AVFoundation, ApplicationServices, CoreGraphics, IOKit, Foundation, Carbon + `swiftCore`/`swiftFoundation`, rpath `/usr/lib/swift` |
| Frontend | vanilla JS ES modules + CSS, Canvas2D ASCII field and waveform; **no package.json/bundler at root** (CI installs Playwright ad-hoc) |
| Config | `tauri.conf.json`: identifier `com.duggal.superflow`, min macOS 13.0, CSP `default-src 'self'` (+ `ipc:`), 1 window 1100×720 dark |

## 4. Backend architecture (`src-tauri/src/`)

Entry: `main.rs:67` `main()` → `tauri::Builder::setup` creates `Runtime::new(app_data_dir, handle)`, `app.manage(Arc<Runtime>)`, `native::register()` (installs global hotkey iff Input Monitoring already granted, on a spawned thread), then `.invoke_handler(generate_handler![…30 commands…])` at `main.rs:70` and `.run()`.

| Module | Role, key items |
|---|---|
| `session.rs` | The state machine + single inference lane. `Runtime{inner:Mutex<Inner>, store, root, tx:SyncSender<Job>(cap 2), app}`; worker thread `superflow-inference` (`work()`). `Snapshot{seq,phase,engine,error,id,partial,final_text,level,speech,insertion,bytes,total,model,milestone}` (serde camelCase). Phases: `idle→starting→recording→processing→normalizing→inserting→complete\|failed`. `publish()` bumps monotonic `seq`, emits `runtime` event **and** drives the native notch (§8). `Purpose{Practice,Local,External(pid),Recovery}` decides insertion (§5). |
| `storage.rs` | `Store(Mutex<Connection>, File-lock)`. One-time `flock` on `instance.lock` (`storage.rs:22`) = single-instance guarantee ("Another Superflow process owns this library"). Tables: `sessions(id,started_at,ended_at,status,raw_text,final_text,insertion_status,error,samples)`, `settings(key,value)`, `dictionary(spoken,canonical)`; indexes on `started_at DESC` / `status`. `begin/raw/final_text/posting/finish/finish_empty/fail` are guarded single-transition UPDATEs (final text and posting are write-once — see §10). `import_legacy()` read-only migrates Superflow 2 DB (schema v1–6) once. |
| `capture.rs` | CPAL mic capture. Default input device, rate 16k–192k, channels summed to mono (`push()`), 8 s `ArrayQueue` ring, 1024-sample blocks. `Pipeline` conditions + resamples; `Spool` persists; level callback throttled to 30 ms (`session.rs` start). Hard limits: 30 min max (`MAX_RECORDING`), permission re-check every 1 s, overrun/source-error stop. First publication at 1280 samples, then checkpoint sync every 150 ms. |
| `audio.rs` | Deterministic, **non-gating** front end. `Conditioner`: 70 Hz high-pass biquad, noise-floor tracking (wide + high band, 10 ms frames), activity estimate for AGC only (gain clamp 0.063–31.62, target RMS 0.10, peak ceiling 0.89, per-sample peak protection). `Resampler`: dual-biquad antialias → exact 16 kHz. `Pipeline = Conditioner + Resampler`. Activity never deletes audio. |
| `audio_spool.rs` | Disk-backed journal per session dir: `audio.source.pcm` (packet framing `rate f64\|pts f64\|count u32\|mono f32`, 20-byte header) + `audio.asr.f32le` (conditioned 16 kHz) + `audio.checkpoint.json{samples,source_bytes,rate}` written via atomic rename after `sync_data` (+ `F_FULLFSYNC` ≤ every 5 s on macOS). `checkpoint()` = only synced prefix is visible to inference. `reconstruct()` rebuilds conditioned PCM from maximal complete raw prefix (torn tail dropped, never fabricated). |
| `audio_publication.rs` | Writer/Reader channel: `AtomicU64` synced count + bounded wake `mpsc(1)`. Inference only ever sees fsynced samples. |
| `inference.rs` | `Engine{asr:OnlineRecognizer, vad:VoiceActivityDetector, cleaner:CleanerWorker}`. ASR config: `encoder/decoder/joiner.int8.onnx` + `tokens.txt`, 16 kHz/80-dim, 4 threads CPU, greedy, endpointing off. Warm-up feeds 1 s silence before `ready`. `recognize()` streams journaled audio with partial-event callback, then flushes trailing context with 4800 zero samples (not journaled). VAD = Silero (`silero.onnx`, threshold 0.30, min-silence 0.8 s, min-speech 0.1 s, window 512, max-speech 30 s) — metadata only: drives `speech` flag, never gates audio. `CleanerWorker` is its own thread `superflow-s1-mini`, jobs over `sync_channel(1)`, 185 s timeout; panic ⇒ worker dead, restart required. `Cleaner::cleanup_group()`: ChatML prompt `[Styling: semi-formal] [Structure: prose] [Context: general]`, empty `<think></think>`, rejects `<\|im_`/`/`<think>` in input, ≤768 prompt tokens, ≤800 output (also budget `input*1.3+32`), 90 s/group, 180 s total deadline, ctx 2048, greedy sampler, 4 threads, `s1.gguf` CPU. Input pre-split by `normalization::cleanup_groups()` (≤1800 B, ≤48 groups, clean boundaries, protected literals never cut). |
| `models.rs` | Pinned artifacts + SHA-256 + exact sizes (`TOTAL = 961,301,337` B ≈ 917 MiB): Nemotron tarball 475,274,007 B from `k2-fsa/sherpa-onnx` release `sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-80ms-int8-2026-06-11`; `s1.gguf` 484,219,808 B from HF `superwhisper/s1-mini-GGUF` (`s1-mini-q4_k_m.gguf`); `silero.onnx` 1,807,522 B from HF `csukuangfj/vad`. `fetch()` = 3 attempts max, integrity failure aborts retries; tar extraction whitelists the 4 required members, ≤1 GiB each, no duplicates; `installed()` re-hashes everything + `asr-manifest.json`. |
| `normalization.rs` | `basic()` (dictionary → catalog → quantities, skipping protected spans: ``` ``` ```/backtick code, URLs, `~/`+absolute paths): user dictionary (`\b…\b` case-insensitive, ordered longest-first by SQL) → `apply_catalog()` (compiled once from `include_str!("vocab.json")`, ~50 KB spoken→canonical table, e.g. "next js"→Next.js) → `normalize_quantities()`/`cardinal()` (English number words incl. lakh/crore, ranges `20–30`, `25 milliseconds`, `$15`, version literals like `GPT-5`, `16.5`). `inspect_s1()` is the production guard after the LLM: rejects changed code/URL/path literals, removed numbers (retraction-aware: `42 no sorry 43` ⇒ 43 OK), changed negation count, >50% truncation on >12-word input, template markers; filler-only ⇒ empty OK. `inspect()` (older, stricter) is now test-only. `format()` = newline normalize + trim only (no reflow). `filler_only()` = um/uh/erm/er/hmm/ah/mm. |
| `native.rs` | Rust side of the Swift bridge (§8). Hotkey callback state machine, `insert()` (post + verify), `notch()` phase→sound mapping, `copy()/play()/make_wave()` (playback WAV built from `audio.asr.f32le`, 16 kHz mono i16). |
| `main.rs` | All 30 `#[tauri::command]`s, `AppError{code,message,request_id}`, `Permissions{microphone,accessibility,inputMonitoring}`. Non-macOS stubs return `unknown`/`unsupported_platform` — the app is macOS-only in practice. |

**Onboarding/permission flow** (gate order matters): 6 setup steps (`web/onboarding.js:11 titles`): Welcome → Permissions → Models → Shortcut → Practice → Ready. `finish_setup` (`main.rs:45`) refuses unless **all** hold: `engine=="ready"` ∧ mic granted ∧ accessibility granted ∧ input-monitoring granted ∧ `practice_passed=="true"` ∧ `shortcut_verified=="true"`; then refreshes hotkey and sets `onboarding="true"` (which skips setup on next launch via `setup_complete`). Shortcut step: `arm_shortcut` sets `shortcut_verified=false`, installs hotkey, arms the one-shot verifier; the next full `Ctrl+Opt+Space` press-release sets it true and emits `shortcut-verified`. Practice: `begin_dictation{practice:true}`; a completed practice sets `practice_passed`.

**Persistence paths** (under Tauri `app_data_dir` = `~/Library/Application Support/com.duggal.superflow/`):
- `dictation.sqlite3` (+WAL sidecars) — sessions/settings/dictionary
- `instance.lock` — flock, held for process lifetime
- `models/` — `encoder.int8.onnx`, `decoder.int8.onnx`, `joiner.int8.onnx`, `tokens.txt`, `s1.gguf`, `silero.onnx`, `asr-manifest.json`, transient `nemotron.tar.bz2` (deleted after install)
- `sessions/<uuid>/` — `audio.source.pcm`, `audio.asr.f32le`, `audio.checkpoint.json`, `playback.wav` (on demand)
- Legacy source (read-only, never moved): `~/Library/Application Support/Superflow/Superflow.sqlite` (hardcoded in `session.rs:work()`).

Settings keys (SQLite `settings` table, all strings): `onboarding` (`true`), `practice_passed`, `shortcut_verified`, `sound` (default on unless `"false"`), `sound_volume` (0–100, default storage absent ⇒ 100), `legacy_import` (`complete|failed|absent`), `word_total_v1` (milestones at 1000/5000/10000/15000, counted transactionally in `Store::finish`; practice/filler/legacy don't count).

## 5. End-to-end data flow

1. **Keypress** — Swift global+local `NSEvent` monitors (`Permissions.swift:installHotkey`, keyCode 49 Space + `Ctrl+Opt`) fire C callback `hotkey(down,target)` (`native.rs:18`). Armed-verification press-release short-circuits to `shortcut_verified` + event. Otherwise `down` (target = frontmost app pid ≠ self captured via `superflow_target`/`currentTarget()`) starts dictation **only if** `onboarding=="true"`; key-up stops a hold. With hands-free enabled, a double press latches until the next press. Esc (callback code 2) cancels only while latched. The runtime stops capture, removes the recording row, publishes idle and discards the journal after the tap drains.
2. **Start** — `Runtime::start(Purpose::External(pid))` (`session.rs`): requires `engine=="ready"`, mic granted (and AX+InputMonitoring for External), creates `sessions/<uuid>/`, `store.begin()`, spawns thread `superflow-capture` → `capture::capture()` (phase `starting` until first sample, then `recording`).
3. **Capture→journal→publish** — CPAL callback → ring → `Pipeline` (condition + resample to 16 kHz) → `Spool.append_source/append_conditioned`; every 150 ms `sync()` fsyncs + atomically rewrites checkpoint + `publication.publish(count)` (`audio_publication.rs`).
4. **Streaming ASR (parallel)** — inference worker `Engine::recognize()` reads only published samples from `audio.asr.f32le`, feeds Nemotron stream in ≤2560-sample chunks, Silero VAD in parallel; partial text + `speech` flag → `update_session` → `publish()` → JS `runtime` event (setup step 4 / Dashboard live text + `waveform.js` meter level at ≤30 ms cadence) and native notch phase 1 with RMS level.
5. **Stop** — key-up (or UI `end_dictation`) sets stop flag → capture thread drains ring, final `sync`+`publish`, returns sample count; capture errors (revoked permission, 30-min cap, overrun, disconnect) fail the session but retain journaled audio.
6. **Finalize (worker)** — join capture result → `store.raw()` → phase `normalizing` → `Engine::cleanup()` (S1-mini per group, `inspect_s1` guard; empty+filler ⇒ `no_speech`, substantive-empty ⇒ error, raw retained) → `normalization::basic(clean, dictionary)` → `format()` → `store.final_text()` (write-once) → phase `inserting`.
7. **Insert or save** — by `Purpose`: `External` ⇒ `store.posting()` (write-once marker) → `native::insert()` (§8) returns `confirmed|posted_unverified|blocked|failed_before_delivery`; `Local` (in-app Record) ⇒ `saved`, `Practice` ⇒ `practice` (+ sets `practice_passed`), `Recovery` ⇒ `recovered` (never auto-inserts). `store.finish()` commits outcome + word milestone atomically → phase `complete` with `insertion` outcome + optional `milestone`. Any error ⇒ `store.fail()` keeps raw/final text; `insertion_status='posting'` becomes `uncertain` on reopen and is **never retried**.

## 6. Frontend map (`web/`)

Single Tauri window (`tauri.conf.json:windows[0]`, label `main`, 1100×720, decorations on, dark). `index.html` has two roots: `.shell` (setup) and `#workspace` (hidden until `setup_complete`); `onboarding.js` is the entry point for both.

| File | Role | Consumes |
|---|---|---|
| `index.html` | Shell markup: identity aside (`#identity-ascii` canvas, ASCII wink, "Speak freely. Keep it here."), `#content`, footer progress + Back/Next + `#status`, `#workspace`, `#toast` | loads `style.css`, `onboarding.js` (module) |
| `core.js` | shared frontend state and IPC | Tauri commands |
| `onboarding.js` | setup, permissions, practice and boot | runtime, shortcut and permissions events |
| `workspace.js` | Dashboard, History and Settings | overview, history, hotkey and preferences |
| `audio.js` | audio preview and seeking | session_audio, play_audio |
| `style.css` | All styling incl. custom cursor SVGs, pixel scrubber/picker, reduced-motion/transparency handling | — |
| `download.js` | `mountDownloadExperience(container)`: models-step progress — pixel-logo canvas + throughput/ETA from `Snapshot{bytes,total,model}`, destroys on step change | `runtime` snapshots (no direct invoke) |
| `ascii.js` | `mountAscii` identity field and sidebar | local canvas glyphs and wink grid |
| `waveform.js` | `meter()`: centre-out Blue-650 pixel meter fed by `Snapshot.level` (real RMS, 90 fps cap, trail+peaks) | `runtime.level` via `appendMeter/set` |
| `sound.js` | WebAudio UI cues: synthesized `classic`/`select`/`mech`, file-backed `done`/`needs` (`sounds/confirm-choice.wav`, `control-invalid.wav`); single bounded priority lane, `blockSound()` mutes during recording/processing | `sound_enabled`/`sound_volume` state pushed from onboarding.js |
| `controls.js` | `scrubber()` (pixel volume slider) + `picker()` (custom dropdown) components used in Settings→General/Sound | commit → `set_sound_volume` |
| `icons.js` | `glyphs` (frozen 9×9 bitmaps) + `pixelIcon(name)` SVG builder; same grid mirrored in Swift notch glyphs | — |
| `cursor-studio.html`, `diether.html` | Standalone labs (inline CSS/JS, fonts from `assets/`) — open in a browser, never in Tauri | none |

## 7. IPC contract

Transport: Tauri `invoke` (args are camelCase JSON; Rust snake_case params) + events. Errors return `{code, message, requestId}` (`AppError`, `main.rs`); most failures use code `runtime_error`. All commands registered at `src-tauri/src/main.rs:70`.

| Command | Args | Returns | Caller |
|---|---|---|---|
| `permission_status` | — | `{microphone, accessibility, inputMonitoring}` ∈ `notDetermined\|granted\|denied\|notGranted\|restricted\|inconsistent\|unknown` | onboarding.js (setup step 1, Settings, focus poll) |
| `request_permission` | `{permission: "microphone"\|"accessibility"\|"inputMonitoring", settings: bool}` | `()` (initiated/opened only — re-read status after) | onboarding.js `request()` |
| `snapshot` | — | `Snapshot` (above; `engine∈missing\|preparing\|ready\|failed`, `phase∈…§4`) | onboarding.js `refreshRuntime()` (also event-driven) |
| `prepare_models` | — | `()` (queues install; progress via `runtime` bytes/total/model) | onboarding.js (step 2, Settings→Engine) |
| `begin_dictation` | `{practice: bool}` | `()` | onboarding.js `record()`; **global hotkey bypasses this** and calls `Runtime::start(External)` directly |
| `end_dictation` | — | `()` | onboarding.js `record()`; hotkey key-up calls `Runtime::stop()` directly |
| `history` | `{offset: u32, query: string≤256B}` | `Entry[]` (40/page; excludes practice/no_speech) | onboarding.js `loadHistory()` |
| `stats` | — | `[count, totalSamples]` | onboarding.js `loadStats()` (Dashboard) |
| `session_audio` | `{id}` | WAV bytes via `ipc::Response` | audio preview in Dashboard and History |
| `overview` | `{days: u32}` | `{dictations, words, samples, recent: [[started_at, words, samples], …]}` | Dashboard and History totals |
| `hands_free` / `set_hands_free` | — / `{enabled: bool}` | `bool` / `()` | Shortcut and Settings |
| `hotkey_state` | — | `idle`, `hold` or `handsFree` | reserved, UI listens to hotkey events |
| `watch_permissions` | `{fast: bool}` | `()` | Permissions and Settings |
| `setup_complete` | — | `bool` (`onboarding=="true"`) | onboarding.js boot → skip to workspace |
| `finish_setup` | — | `()` (gated §4) | onboarding.js step 5 |
| `dictionary` | — | `[[spoken, canonical], …]` (≤1000, longest-first) | onboarding.js `loadDictionary()` + normalization |
| `add_word` | `{spoken, canonical}` (1–128 B each) | `()` | onboarding.js Dictionary form |
| `remove_word` | `{spoken}` | `()` | onboarding.js Dictionary list |
| `copy_text` | `{text≤1 MiB}` | `()` (Swift pasteboard set; flushes pending insert-restore) | onboarding.js History→Copy |
| `play_audio` | `{id}` | `()` (builds `playback.wav`, Swift `AVAudioPlayer`) | onboarding.js History→Play audio |
| `recover_session` | `{id}` | `()` (re-runs ASR→cleanup from journal; never inserts) | onboarding.js History→Recover |
| `sound_enabled` / `set_sound` | `{enabled: bool}` | `bool` / `()` | onboarding.js Settings→General (sound row), boot restore |
| `sound_volume` / `set_sound_volume` | `{volume: u8 0–100}` | `u8` (default 100) / `()` | onboarding.js scrubber/steppers; 0 or disabled ⇒ native feedback stopped |
| `legacy_status` | — | `"complete"\|"failed"\|"not_found"` | onboarding.js Settings→Engine |
| `arm_shortcut` | — | `()` (requires AX+IM granted; sets `shortcut_verified=false`, installs hotkey) | onboarding.js step 3 |
| `shortcut_verified` | — | `bool` | onboarding.js step 3/boot |
| `repair_shortcut` | — | `()` (refused while recording/starting; requires AX+IM) | onboarding.js when permissions become granted |

Events (Rust → JS, via Tauri events):

| Event | Payload | Fired on |
|---|---|---|
| `runtime` | full `Snapshot` (monotonic `seq`) | every `publish()` — i.e. every state/level/partial/download change; JS drops stale `seq` |
| `permissions` | `{microphone, accessibility, inputMonitoring}` | native permission status updates |
| `hotkey` | `{state: "idle" \| "hold" \| "handsFree", down: bool}` | shortcut presses, releases and mode changes |
| `shortcut-verified` | `true` | verified press-release during arming (`native.rs:hotkey` → `Runtime::shortcut_verified()`) |

There are **no** JS→Rust events and no other windows. The notch is pure Rust→Swift (below), not a webview.

## 8. Native macOS layer

Live bridge = one Swift file (`src-tauri/native/Permissions.swift`, 402 lines) compiled by `build.rs` into `libsuperflow_permissions.a` and linked statically; Rust calls it via `unsafe extern "C"` blocks in `main.rs` and `native.rs`. All AppKit work is dispatched to the main thread (`run_on_main_thread` + `mpsc` reply with timeouts: permission 10 s, hotkey install 3 s, insert 5 s + verify 2 s, copy/play 3 s).

C ABI surface (Swift `@_cdecl` → Rust):

| Symbol | Does |
|---|---|
| `superflow_permission_status(kind)` → `0 notDetermined, 1 granted, 2 denied, 3 ?, 4 notGranted(AX untrusted), 5 restricted, 6 inconsistent` | kind 0 `AVCaptureDevice`, 1 `AXIsProcessTrusted()`, 2 `CGPreflightListenEventAccess` + `IOHIDCheckAccess(ListenEvent)` (either alone ⇒ inconsistent) |
| `superflow_request_permission(kind, settings)` → `1 initiated` | mic: `requestAccess` once (in-flight guard); inputMonitoring: `CGRequestListenEventAccess`; else opens System Settings pane `Privacy_Microphone/Accessibility/ListenEvent` via `x-apple.systempreferences:` URL. Returns initiation, not the grant. |
| `superflow_install_hotkey(callback)` → `1 ok` | global + local `NSEvent` monitors for Space with Ctrl+Opt, non-repeat, `keyHeld` latch; captures target pid on key-down (`superflow_target`/`currentTarget()`, records `focusAtStart` AX element). Refuses without ListenEvent access. |
| `superflow_insert(targetPid, utf8)` → `1 posted, 2 blocked, 3 clipboard-failed` | Guards: trusted AX, secure-input off, target==focus pid at start AND still frontmost, same focused AX element, not secure text field, no held Cmd/Opt/Ctrl/Shift/Fn. Snapshots **all** pasteboard representations (≤64 MiB total, else refuse untouched), sets text, posts layout-aware Cmd+V (`pasteKeyCode()` resolves physical V key via `TIS`/UCKeyTranslate — Dvorak-QWERTY safe) to target pid only, restores original clipboard after 1.2 s (guarded by changeCount + generation). Computes expected post-paste AX value for verification when readable. |
| `superflow_verify_insert()` → `1 match` | Re-reads target AX value == expected; one-shot (clears record). `native.rs:insert` sleeps 180 ms then verifies ⇒ `confirmed`, else `posted_unverified` (never auto-retried). |
| `superflow_notch(phase, level)` | Non-activating `NSPanel` at the physical notch/screen top (`QuietPanel`, ignores mouse, `mainMenu+3`, all spaces, fullscreen-auxiliary). `PixelNotchView`: phase 1 = live 15-column pixel waveform (60 fps timer, reduce-motion aware), phases 5/2/3/4/6/7 = static 9×9 glyphs + label (Starting/Processing/Saved/Needs you/No speech/`N words`); auto-hides (2.4 s, 5 s for failed/milestone). Phase int from `session.rs:publish`: 0 idle, 1 recording, 2 processing/normalizing/inserting, 3 complete, 4 failed/blocked/failed_before_delivery/posted_unverified, 5 starting, 6 no_speech, 7 milestone (level=milestone count). |
| `superflow_feedback(bytes, len, volume)` | `AVAudioPlayer` one-shot; `len==0` = stop. Rust embeds `web/sounds/control-invalid.wav` (phase 4) and `confirm-choice.wav` (phase 7) at `include_bytes!` time; gain `0.65 × sound_volume`; suppressed when `sound=="false"`. Phase 1/5 transitions call it with null (stop). |
| `superflow_copy(text)` / `superflow_play(path)` | Pasteboard set-string (cancels pending insert-restore) / `AVAudioPlayer` file playback for History. |

`macos/Superflow/Services/Permissions.swift` is a **different**, SwiftUI-side permissions model for the prototype — not the live bridge.

## 9. Build / run / test / package

No `package.json`, `Makefile`, or pinned Tauri CLI in repo — frontend is served raw from `web/` (`frontendDist: "../web"`). Assumes Xcode CLT (`xcrun swiftc/jam`) for `build.rs`.

```sh
# dev (requires tauri-cli installed separately; version unpinned upstream)
cargo tauri dev --manifest-path src-tauri/Cargo.toml   # or: cd src-tauri && cargo tauri dev

# backend only (CI "native" job, macos-15)
cargo build   --manifest-path src-tauri/Cargo.toml
cargo clippy  --manifest-path src-tauri/Cargo.toml --all-targets
cargo test    --manifest-path src-tauri/Cargo.toml --bin superflow

# model acceptance (downloads ~917 MiB pinned models! slow, macOS `say` fixtures)
cargo test --manifest-path src-tauri/Cargo.toml --test model_acceptance production_models_execute -- --nocapture

# browser UI test (CI "browser" job, ubuntu)
for f in web/*.js; do node --check "$f"; done
npm install --no-save --no-package-lock playwright@1.51.1 && npx playwright install --with-deps chromium
node tests/onboarding.mjs     # serves web/ itself; screenshots onboarding/dashboard/settings/…

# portable core tests (CI "core" job)
cargo test --manifest-path tests/core/Cargo.toml
```

Packaging (`tauri.conf.json:bundle`): `targets:["app"]`, icons `icon.icns`+`icon.png`, `minimumSystemVersion 13.0`, `Info.plist` merged. **No signing/notarization config was found** (no entitlements, no `APPLE_*` env, no CI sign step) — treat release signing as an open gap, not a hidden step. Runtime model install needs outbound HTTPS to GitHub releases + Hugging Face only when `engine != ready`.

## 10. Conventions, invariants & troubleshooting

Invariants engraved in the code (breaking them reopens fixed bugs):

- **Text is never posted twice.** `final_text` and `posting` transitions are write-once (`storage.rs:33-34`); a crash between post and verify leaves `uncertain` forever — displayed, never retried.
- **Only fsynced audio is inference-visible** (`audio_publication` + checkpoint); a torn final packet is dropped by `reconstruct()`, never padded into speech.
- **VAD/conditioner never gate audio.** Silero + `Conditioner` activity are metadata/gain only (`inference.rs`, `audio.rs` header).
- **Cleanup may not invent or delete protected content** — code spans/URLs/paths/numbers/negation are counted before/after (`inspect_s1`); violations keep raw ASR text and fail the session visibly.
- **Paste is all-or-nothing**: clipboard snapshot failure, secure field, stale focus, or held modifier ⇒ `blocked` without touching the target app.
- **One inference lane, one active recording.** `Runtime.tx` capacity 2; `start()` refuses if `active.is_some()`; the S1 worker is serial (`sync_channel(1)`).
- **JS never invents state**: `runtime` snapshots are authoritative (monotonic `seq`, stale dropped); permissions are re-read from TCC/AX/HID, never localStorage (localStorage only for hover-cue preference).

| Symptom | Look here first |
|---|---|
| Hotkey does nothing | `native.rs:register/refresh_hotkey` (only auto-installs if IM granted at launch), `Permissions.swift:installHotkey` guards, `onboarding=="true"` gate in `native.rs:hotkey`, AX+IM status via `permission_status` |
| Shortcut test never verifies | `arm_shortcut` → `SHORTCUT_ARMED` one-shot in `native.rs:hotkey`; check `shortcut_verified` setting + `shortcut-verified` listener (`onboarding.js:253`) |
| Text lands in wrong app / not at all | `Permissions.swift:insertText` guards (focus pid/element, secure field, modifiers); outcome in `Snapshot.insertion` / History `insertion_status` (`blocked` vs `posted_unverified` vs `uncertain`) |
| Clipboard clobbered after dictation | restore path in `insertText` (1.2 s timer, changeCount guard); `copy_text` flushes pending restore |
| Recording with no transcript | capture errors retain journal: check `sessions/<id>/` checkpoint + History→Recover; `capture.rs` permission-revoke/overrun errors; `No durable microphone audio` ⇒ `inference.rs:recognize` saw 0 published samples in 10 s |
| Models stuck / "failed" | `models.rs:installed/fetch` (SHA/size pins), `prepare(false)` at boot vs `prepare_models` install=true; progress fields `bytes/total/model` on Snapshot; archive left at `models/nemotron.tar.bz2` ⇒ interrupted install |
| Cleanup keeps raw text / session fails empty | `normalization::inspect_s1` rejection reason in `Snapshot.error`/session `error`; token limits in `inference.rs:cleanup_group`; filler-only is **success** (`no_speech`), substantive-empty is an error by design |
| Second launch exits immediately | `storage.rs:instance.lock` flock — another instance owns the library |
| Notch missing/wrong panel | `session.rs:publish` phase mapping → `native.rs:notch` seq dedupe → `Permissions.swift:updateNotch/PixelNotchView`; sound side: phase 4/7 embedded WAVs + `sound`/`sound_volume` settings |
| Legacy history missing | `session.rs:work()` boot import (idempotent, gated on `legacy_import != complete`); Settings→Engine `legacy_status`; source DB left untouched at `~/Library/Application Support/Superflow/` |
| Onboarding loops back | `finish_setup` gate list (`main.rs:45`): engine ready ∧ 3 permissions ∧ `practice_passed` ∧ `shortcut_verified` — the failing conjunct is the fix |

## 11. Dead / legacy / experimental — ignore for the live app

- `OLD-SUPERFLOW/` — entire Superflow 2 tree (own AGENTS/architecture/rules, Swift/Rust experiments). Historical reference only; the live legacy **data** import reads its SQLite output, not this code.
- `macos/` — untracked SwiftUI prototype (demo data, Metal shaders, bundled demo audio). Shares branding/tokens with the live app but zero runtime connection to Rust/models. Don't confuse its `Services/Permissions.swift` with `src-tauri/native/Permissions.swift`.
- `web/cursor-studio.html`, `web/diether.html` — standalone design labs shipped in `web/` (so they're copied into the bundle) but unreachable from any Tauri window.
- `normalization::inspect()` — superseded by `inspect_s1()` in production; kept alive only by unit tests. `storage::atomic()` is live (models + spool).
- `src-tauri/gen/schemas/`, `Cargo.lock` — generated artifacts (lockfile currently untracked in git status); regenerate, don't hand-edit.

## 12. Open ambiguities (verify before relying)

- **Signing/notarization**: nothing discoverable in-repo (no entitlements/CI step/env) — distribution flow is undocumented here.
- **Tauri CLI version** for `dev`/`build` is unpinned (only the `tauri`/`tauri-build` 2.x crates are pinned).
- **`native::insert` code `0`** maps to `"confirmed"` in Rust, but current Swift returns only 1/2/3 — the `0` arm looks unreachable today.
- **`macos/` intent** (future native rewrite vs pure UI study) cannot be determined from the tree alone — it is demo-data driven today.
