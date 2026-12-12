# Cleanup comparison on 40 hard clips

DEGRADED replay. Raw inputs matched exactly across the previous and current cleanup binaries. Disagreement is normalized word edit distance against 1,983 Willow words. The 40 clips are the manifest prefix.

| Language and cleanup | Disagreement | Failures | Numbers kept | Script flips |
|---|---:|---:|---:|---:|
| Auto, previous | 88.10% | 7/40 | 18/81 | 18/40 |
| Auto, current | 98.44% | 0/40 | 26/81 | 24/40 |
| English, previous | 31.32% | 3/40 | 50/81 | 0/40 |
| English, current | 27.33% | 0/40 | 58/81 | 0/40 |

Failed rows count as empty output. Current cleanup falls back to raw groups, which can add many mismatched words in auto mode. English raw kept 63/81 numbers. The stricter single-digit experiment kept 61/81 after cleanup, but fallbacks went from 5 to 8 groups, median disagreement rose from 27.99% to 28.27% and one fewer clip ended with punctuation. Rejected. Proof in `.proof/codex-pass/{baseline,clean-auto,legacy-en,clean-en,candidate}.score`.

# Paired replay on December 12

DEGRADED. Rebuilt from the checked-in source. All 40 baseline raw texts reproduced exactly with auto. The manifest labels all 40 English. On 1,983 normalized Willow words, forced English reduced raw disagreement from 104.99% to 30.06%, script flips from 25/40 to 0/40, and increased number retention from 29/81 to 63/81. Willow agreement measures similarity only. See `.proof/codex-pass/{sha,auto.score,en.score}`. The earlier handoff follows.

# Handoff: transcription quality work (stopped 2026-12-12)

The quality agent was stopped by the user before it reported. The main session wrote this from what it left on disk. Read `summary.md` first; this file covers only the transcription-quality work.

## Where it stands

**A real baseline exists, on the hardest clips only.** 40 of the planned clips ran through the production engine (Nemotron streaming, conditioner, S1-mini cleanup, normalization) before the run was stopped. These 40 are the previously known-bad set: noisy, loud, quiet and Hinglish clips. They are not a representative sample, so do not quote them as overall quality.

Numbers below are agreement with Willow's transcripts (Willow's output, not ground truth). Scoring script: `.proof/quality-20261212/scripts/score.py`.

| | Raw ASR | After cleanup |
|---|---|---|
| Word disagreement vs Willow | 105% | 88% |
| Clips that came out in Devanagari when Willow wrote Latin | 25 of 40 | 18 of 40 |
| First word kept | 7 of 40 | 7 of 33 |
| Last word kept | 15 of 40 | 13 of 33 |
| Numbers kept | 29 of 81 | 18 of 81 |
| Negations unchanged | 7 of 24 | 7 of 24 |
| Cleanup failed (session lost) | — | 7 of 40 (both very long clips fail) |

Normal-level clips do much better: 65% disagreement after cleanup on 17 clips. Noisy and loud clips are at or above 100%.

**The biggest single problem is script flips.** With the language set to `auto`, Nemotron writes Hinglish and noisy English in Devanagari, so the text doesn't match what the user said. That one issue drives most of the error. The forced-English A/B test was never run.

**Cleanup makes numbers worse:** 29 of 81 numbers were kept in raw text, but only 18 of 81 after cleanup. It also fails outright on long dictations.

## Code changes (committed in aa27f6d; unit tests pass, NOT benchmarked)

- `src-tauri/src/inference.rs`
  - `ASR_LANGUAGE` constant (still `"auto"`).
  - `Engine::recognize_in(language, …)`, so benchmarks can A/B the language. `recognize()` behaves as before.
  - Cleanup input split by S1 tokens, 160 per group, instead of bytes.
  - A failed group keeps that group's raw text instead of failing the session.
  - `S1_FALLBACK_GROUPS` counter.
- `src-tauri/src/normalization.rs` (+309 lines)
  - `cleanup_groups_by` (balanced token-bounded splitting, never cuts inside code, URLs or paths).
  - `join_groups` (single space instead of invented paragraph breaks).
  - `group_text`.
  - Spoken-number protection in the cleanup guard, so "twenty five" can't be dropped. Includes retraction handling and new unit tests.
- `src-tauri/tests/model_acceptance.rs`: compile fix (includes `session_audio.rs`), which fixes `cargo clippy --all-targets`.
- `src-tauri/tests/willow_bench.rs` (new, `#[ignore]`): the benchmark harness. It calls the production modules and records raw, cleaned and final text, latency, memory and partials per clip.

None of these changes has been benchmarked. The baseline ran on code equivalent to the committed version. Before keeping any of it, run `cargo test --bin superflow`, then rerun the same 40 clips and compare.

## How to reproduce

- Clip pool: `.proof/quality-20261212/pool.jsonl` (29,043 Willow recordings with metadata). Selected set: `manifest.tsv` (built by `scripts/select_stage1.py` and `scripts/select_stage2.py`).
- Run: `.proof/quality-20261212/scripts/bench_batches.sh <run_name> .proof/quality-20261212/manifest.tsv pipe:auto 1`
  - It takes the heavy-job lease per batch, writes `runs/<run_name>/rows.jsonl` plus `provenance.txt`, and resumes skipped batches via `.done` markers.
  - The baseline stopped after batch `b_ab`; batches `b_ac` and `b_ad` are not run.
- Score: `python3 -I .proof/quality-20261212/scripts/score.py runs/<run>/rows.jsonl --field final` (or `--field raw`). Aggregates only; per-clip detail goes to `--out`.
- A/B the language: rows carry an `arm`. Pass `pipe:en` (or several arms) to `bench_batches.sh` once `recognize_in` is wired into the harness arms.

## Cohere Transcribe 2.0 nano

Not evaluated. The Hugging Face cache folder exists but is empty (4 KB). The model was never downloaded. The runner script `scripts/cohere_run.py` was written but never run. Disk is the constraint: about 5 GB free, and the model plus torch needs roughly 3 GB. Cohere doesn't support Hindi and doesn't stream, so at best it could be a second pass on English after release.

## Next steps, in order

1. Run the forced-English A/B on the 40 clips (`pipe:auto` vs `pipe:en`). This is the largest likely win.
2. Unit-test, then benchmark the uncommitted cleanup changes (token splitting, number protection) against the baseline. Keep them only if failures drop and numbers-kept rises without new regressions.
3. Finish batches `b_ac` and `b_ad`, then add a representative sample (normal-level, mixed lengths). Without it there is no honest overall number.
4. Only then, Cohere nano, and only if disk allows.

## Privacy

`.proof/quality-20261212/` holds the user's real dictation (179 MB, including decoded audio). It is git-ignored. Never commit it, and report aggregates only.
