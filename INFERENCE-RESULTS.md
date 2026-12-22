# English dictation on an 8 GB Apple M1

## Same audio, two Superflow versions

The release-mode Rust replay used the production audio conditioner, journal, streaming recognizer and editor on macOS 27.2. Both versions used English and the same 12 WAV files, 63.03 seconds in total. The baseline was b64df48 with Nemotron 3.5 and S1 Mini. The candidate used the 560 ms INT8 native streaming export of Nemotron Speech, Silero VAD v5 and OpenWhispr Q4_K_M. ASR and VAD ran on CPU. llama.cpp reported 25 of 25 layers offloaded to Metal.

| Measure | Baseline | Candidate |
|---|---:|---:|
| Final words per minute including processing | 94.6 | 151.5 |
| Median first partial | 1,451 ms | 1,073 ms |
| Median audio end to raw | 2,733 ms | 363 ms |
| Median editing | 515 ms | 382 ms |
| Median audio end to edited text | 3,248 ms | 773 ms |
| Slowest audio end to edited text | 8,401 ms | 1,215 ms |
| Process startup model load and warmup, one run | 17.89 s | 14.94 s |
| Maximum resident memory | 1,447 MiB | 1,192 MiB |
| Process CPU time including startup | 498.36 s | 136.29 s |
| Raw substitutions / insertions / deletions | 10 / 0 / 13 | 7 / 0 / 1 |
| Raw word errors across 192 reference words | 11.98% | 4.17% |
| Selected formatting and correction checks | 2/4 | 4/4 |

Throughput divides final whitespace-separated words by audio duration plus the paired end-to-raw and editing times. More words can also mean unwanted text. Timing starts with paced publication and excludes hotkey handling, microphone post-roll, dictionary processing and paste. First partial is measured from the start of the clip. Startup includes loading and silent prewarm with uncontrolled OS caches. Each run used a single persistent engine. The system had other work running. These are single-run observations.

## Speech rate

One 19-word sentence per rate, synthesized locally with Samantha and adjusted to duration with AVAudioUnitTimePitch. This measures handling of controlled speech rates. It cannot establish performance on spontaneous speech at those rates.

| Spoken WPM | Baseline effective WPM | Candidate effective WPM | Raw errors before → after |
|---:|---:|---:|---:|
| 100 | 54.5 | 90.4 | 3 → 1 |
| 150 | 76.2 | 135.5 | 3 → 0 |
| 200 | 112.3 | 178.4 | 2 → 1 |
| 250 | 136.1 | 210.2 | 2 → 1 |
| 300 | 156.1 | 251.2 | 2 → 1 |

The candidate sometimes changed “the revised project notes” to “a revised project notes”. Technical vocabulary passed in both runs. The candidate preserved the question mark, resolved a spoken name correction and rendered $45 and 3:30. The baseline missed the correction and question. The quiet copy at 0.005 gain had one raw error in each version. Additive Gaussian noise at 700 PCM16 units produced two errors before and one after. Attenuation cannot establish whisper accuracy.

## Model selection and limits

The initial 80 ms native streaming export had a 6,092 ms median backlog after audio ended. The larger native chunk reduced that backlog. Decoder context padding also changed between the trials. Both exports were INT8. No full-precision ASR comparison was completed.

Replaying the same 12 raw strings through Q4_K_M and Q8_0 produced identical final strings. Median edit times were 431 and 517 ms respectively under concurrent load. Q4_K_M stays selected. Later capitalization, paragraph breaks and explicit layout commands were checked separately. These timings predate those final formatting changes.

The harness is in `src-tauri/tests/willow_bench.rs`. Set `BENCH_ARMS=pipe:en`, `BENCH_LIVE=1`, `BENCH_CLEANUP=1`, a tab-separated `BENCH_MANIFEST` of IDs and 16 kHz mono WAV paths and a fresh `BENCH_OUT`. Run the ignored release test with `--exact willow_bench`. Keep all recordings, reference texts and per-recording outputs local.

The replay does not validate live microphone interruptions, real whispering, paste into another application, GPU utilization, flawless long sessions or superiority to Willow. Review the model licenses before distribution.
