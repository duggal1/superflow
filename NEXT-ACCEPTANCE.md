# Superflow 3 acceptance: product and runtime

## Structure
Primary: local dictation and reliable delivery into the intended app. Secondary: history, recovery, dictionary, sound and engine settings. Meetings must be separate explicit capture sessions, never background listening. Keep the durable capture and storage foundation. No fictional activity, no decorative copy, no raw-text insertion when S1 fails.

## Plan 1: product
- Black canvas #000, cards 950 #0A0A0A, controls 925 #101010, hover 910 #141414, outside controls 940 #0D0D0D. Blue 600 primary with inset glow and blue 500 hover. This intentionally overrides generic descending nesting. Use one type/spacing/radius scale.
- Exact Superflow 2 display face TRJNDaVinci-Italic-Trial and Instrument Sans; local reference until redistribution rights established. Custom integral pixel icons and original Pixelated cursor pack. Preserve keyboard focus and native text cursor.
- General, Engine, Dictionary settings; actual bundled sound previews, one cue at a time, muted during capture. Measured blue center-out waveform with no idle animation. Native Lumen glass notch, nonactivating, compact with expanded terminal states. CSS approximation on sidebar, not a claim of Apple compositor equivalence.
- Acceptance: inspect retina and ordinary screens; keyboard, narrow window, reduced transparency/motion, notch geometry across Spaces/external monitor, preview audio, all error states.

## Plan 2: runtime
- Durable microphone capture, single journal and database owner; Silero metadata only, Nemotron 3.5 streaming 80ms INT8. Separate persistent S1 Mini worker with bounded queue, one resident model, 800 generated tokens per group, explicit timeout/error; no model substitution, no raw insertion on failure. Retain original audio and text for explicit recovery.
- Basic normalization, S1, protected quantities/code/path/negation inspection, final formatting. Lexical checks are not full semantic guarantees. Protect secure input and target focus. Never paste into password fields. No duplicate paste or automatic uncertain retry.
- Next gate: actual replay corpus and M1 measurements; profile context creation and native decode; reuse only verified stable prefixes, avoid duplicate model memory. Process-level worker supervision remains unimplemented (threads are not process isolation).
- Meetings: port explicit microphone/system capture, timestamped segments and document projection from Superflow 2 only with consent, separate channels, durable stop/recovery/export, attribution confidence and real recording tests. Do not fabricate meeting UI or transcripts.
- Targets, not measurements: capture p95 <=50ms, first partial <=400ms, short stop-to-insertion <=1s, M1 peak <=2GB; 60 FPS during capture and 120 where supported. Test long sessions, whisper/noise, SIGKILL, corrupt models, disk-full, disconnect, permission revocation and focus changes. Record latency distribution, WER and peak RSS. Build and browser CI do not satisfy physical release acceptance.

## Known limits
Trial font binary not bundled; installed local face resolution unverified. Native glass is notch-only. Meeting capture, process-level supervision, full legacy parity and hardware performance are not complete. No release-quality claim.

## Startup and S1-min​i refinement
Prewarm real ASR decoder kernels and a real S1-mini generation before ready; first durable publication targets 80 ms, subsequent checkpoint cadence unchanged, bounded notification channel replaces polling. Measure before/after first sample, first partial, release and cleanup p95 on the same M1. A 10x speed improvement is a goal, not a measured result. S1-mini by Superwhisper receives the documented control line and raw transcript; greedy decoding and input-scaled generation ceiling up to 800. Filler-only empty output is an explicit non-insertion state. App dictionary follows the model; explicit corrections and spoken numerals are permitted, existing code/paths/numbers/negation are checked. No alternate model or raw insertion. Real model replay still required. Swift TCC statuses come from live framework queries; conflicting input-monitoring probes are surfaced, not guessed. Request acceptance is not grant. Re-check on focus and during capture.

Actual model gate: native CI downloads pinned models and runs S1-mini on filler, correction, email and negation cases, plus Nemotron on synthesized macOS speech. These are not microphone or M1 benchmarks. Session telemetry logs only UUID, stage and elapsed milliseconds, never transcript. Required before claiming model integration success. Upstream S1-mini name and author retained; review the pinned LICENSE/NOTICE before release or weight redistribution (https://huggingface.co/superwhisper/s1-mini-GGUF).

## Model replay failure and correction
CI 47521545632 downloaded and loaded pinned weights; build, Clippy, 27 native tests and browser/core checks passed, but actual S1-mini warm-up exceeded its deadline. Logs showed virtual Metal with no SIMD-group matrix multiply and expensive graph splits, plus a 4096-token context allocation. Select CPU explicitly for the same S1-mini weights on all machines (not a runtime fallback), disable GPU operation/KQV offload, and size context to 2048 and batch to 768 for the existing 590-input/800-output budgets. Keep the warm-up deadline and real model gate intact. Hypothesis must be confirmed by CI and physical M1 measurements. No claim that CPU beats native Metal until benchmarked.

PR #6 replay failure: actual Nemotron transcript lost the final word (desk) after otherwise successful S1 cases. Add the upstream Nemotron streaming example's 300 ms decoder-only tail padding before input_finished (https://github.com/k2-fsa/sherpa-onnx/blob/master/c-api-examples/streaming-nemotron-c-api.c). Preserve original sample accounting and test assertions. This is a candidate root-cause correction; actual replay verification required.
