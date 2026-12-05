# Superflow 3: implementation and release contract

## Product boundary
- Primary action: hold a global shortcut, speak, release, receive the cleaned words in the original focused app.
- Secondary: truthful six-step onboarding, local history, audio playback/recovery, and settings.
- Part 1 has no meetings, accounts, cloud inference, themes, or decorative AI features. Part 2 is gated on native dictation acceptance.
- One Rust-owned session and inference lane; Swift handles macOS-specific permissions, hotkey, focus and insertion. The UI projects authoritative events.
- Preserve Superflow 2 and its data; all migration is read-only at the source and idempotent at the destination.

## PR sequence
1. Existing PR #2: actual capture, model store, inference, session, storage, native bridge and onboarding/workspace foundations. Keep draft until build and tests pass.
2. Runtime hardening (this branch): single process ownership, automatic read-only legacy import, bounded capture and cleanup, model retry, cancellation/timeout, normalization and data protection. Validate the real modules with independent tests. Do not post recovered text automatically.
3. Experience and acceptance: complete onboarding/workspace, permission repair, history and settings, shortcut behavior, motion and pixel notch; actual browser UI tests, native build/lint, and device acceptance. No claim of release without physical evidence.

## Backend specification and ownership
| Boundary | Responsibility | Failure behavior |
| --- | --- | --- |
| capture | CPAL stream; preallocated bounded callback queue, mono conditioning, original PCM before downstream work | microphone missing/disconnected, ring overflow, disk failure and max duration stop capture; persist available audio |
| audio_spool | durable source packet framing, 16 kHz conditioned PCM, atomic checkpoint | recover maximal complete prefix; never fabricate samples |
| models | pinned artifacts, exact sizes and SHA256, restricted archive extraction, atomic promotion | explicit retry/progress; no automatic alternate model/provider |
| inference | one resident Nemotron INT8 recognizer and S1 model, one stream per recording, Silero metadata | preserve raw data on decode/cleanup error; do not gate manual audio by VAD |
| normalization | contextual numbers and terminology, protect code/URLs, one semantic pass per bounded group, deterministic inspection/format | protect quantities, negation and identifiers; reject destructive or repeated output |
| session | state machine and monotonic event sequence, one active capture, separate readiness, final text persisted before paste | end ownership only after capture exits; unknown delivery never auto-retried |
| storage | SQLite WAL, versioned migrations, indexed queries, immutable final text, single-instance lock | idempotent recovery; legacy database opened read-only, originals never moved or deleted |
| native | permissions, shortcut ownership, nonactivating notch, target focus, secure-input and pasteboard checks | no paste to self, stale target or secure field; posted-unverified is not confirmed |

Limits: 16 kHz ASR; 8 seconds callback ring; 30 minute recording maximum; model transfer connect 15 s, total 900 s, at most 3 transient attempts; cleanup bounded to 4096 context and 90 s per group with overall deadline; history page 40; query 256 bytes; dictionary 1000 entries, 128 bytes per field; clipboard 64 MiB snapshot; UTC timestamps; UUID identifiers. Native commands return code/message/request_id; no external HTTP server.

Data contract: sessions, settings, dictionary; unique session IDs, one final payload, durable posting marker, no automatic replay after external delivery becomes uncertain. Legacy imports retain raw and cleaned dictations, exclude meetings, preserve scoped dictionary rules in original database rather than broadening them. Imported audio remains in old app unless a verified migration is implemented. Do not invent historic insertion outcomes.

## Onboarding and frontend
Dark-only, one blue accent, black primary action. Reuse DESIGN.md. Spacing 4/8/12/16/24/32/48/96; radii 20/28/40/full, 44px action hit target, 50px primary. Inset lighting; no decorative outlines or outer shadows. Serif title and system sans. Custom SVG cursor; original local painterly shader; licensed sounds at low volume and muted during recording; reduced motion respected.
- Welcome: real shader render and one action, no extra chrome.
- Permissions: actual OS status, grant/denied/revoked/repair; polling only while pending; no simulated grant.
- Models: real verified bytes, initialization separate from download, retry/error/ready. No "ready" until models load.
- Shortcut: exact current binding, test native shortcut; reject self/focus conflict.
- Practice: record, display measured waveform and real partial/final text, stop, retry, report failure; require successful practice before completion.
- Ready: persist server-side setup completion; no fabricated readiness.
- Dashboard: one live dictation action, honest state, saved dictation count, recent history. No fake metrics.
- History: search, stable paginated order, original and final text, copy, playback and recover; distinguish posted, blocked, failed, imported and uncertain. Imported audio is not presented as locally playable.
- Settings: repair permissions, model readiness, shortcut, audio preferences, dictionary CRUD, migration status. No unsupported toggles.
- Notch: compact nonactivating native panel, actual audio pixel amplitude, no fake listening, distinct processing/error/delivery states. Do not obscure the hardware notch or steal focus.

## Verification matrix
- Core: actual audio conditioning, resampling, torn audio journal, migration/idempotence, protected literal/number/parser and duplicate paste-marker tests. 
- Browser: syntax, real shader pixels, navigation, accessibility, reduced motion, empty/error/disabled states. Test doubles may exercise UI contracts only, never substitute for native evidence.
- Native: build, test, lint and release bundle on Apple Silicon; resolve compiler and linker errors, no disabled tests.
- Device: signed app permission flow; cold/warm recording, whispers/far/near/noisy, focus changes, secure fields, clipboard rich data, keyboard layouts; 100 consecutive dictations and 30-min soak, disk full, interrupted process, provider failure. Measure first sample/partial/stop/final insertion latency and RSS; compare word error rate on paired corpus. Capture p95 target 50ms, partial 400ms, final ASR 250ms, short insertion 1s, warm RSS 1.5GB, peak 2GB, no loss or duplicate paste. These are targets, not measurements.
- Native hardware and model quality are independent of CI success. Keep PRs draft until gate met; do not automatically merge. 

## Remaining risks, not successes
Actual native compilation, the real pinned model download and inference, full Superflow 2 normalization parity, S1 long-text semantic accuracy, physical shortcut and insertion, 60/120Hz motion, migration of audio archives and measured M1 performance require evidence. Do not mark any of these complete on source inspection alone. 
