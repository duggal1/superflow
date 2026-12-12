//! Problem 1 onset/tail sweep against the REAL pinned Nemotron model.
//!
//! Model: `${SUPERFLOW_MODEL_DIR:-~/Library/Application Support/Superflow/Models/SherpaOnnx/sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-80ms-int8-2026-06-11}`
//! (encoder/decoder/joiner.int8.onnx + tokens.txt). This test NEVER
//! downloads anything and fails loudly if the model is missing.
//!
//! What is production code vs simulation, honestly:
//! - Recognizer construction mirrors `inference.rs` Engine::load
//!   (16 kHz/80-dim, 4 threads CPU, greedy, endpointing off, language
//!   auto) and the streaming feed mirrors `Engine::recognize`
//!   (2560-sample chunks, decode-while-ready). Engine::load itself
//!   cannot run here: that model dir has no silero.onnx / s1.gguf, so
//!   VAD + S1 cannot load. The boundary logic under test IS production:
//!   `session_audio::PreRoll::take_segment`, `assemble` semantics,
//!   `post_roll_cut` (offline twin of the tap's `PostRoll::poll`) and
//!   `flush_padding` (the exact helper `inference.rs` now flushes with).
//! - BEFORE = old boundary rules reimplemented on the same audio:
//!   capture starts at trigger (nothing before it), stream drops at
//!   key-release (nothing after it), final partial chunk flushed with
//!   4800 hard zeros (old inference.rs:61).
//! - Axis: `offset_ms` = trigger time minus speech onset (negative =
//!   trigger early, positive = trigger late by that much). Handler
//!   lateness passed to `take_segment` is `max(0, offset)` (Swift
//!   reports handler-event delay >= 0). Fixed 2026-12-11: the first
//!   version inverted the sign and clamped negatives to on-time, so
//!   late triggers were never exercised; results under that axis are
//!   preserved in sweep-full-current.log and superseded by v2.
//! - AFTER = pre-roll backtrack segment attached + post-roll hang
//!   audio included + noise-floor dither flush.
//! - The timeline is conditioned once through the production
//!   `audio::Pipeline` (16 kHz) before slicing, for both sides.
//!   Conditioner gain attack is the P3 lane and is NOT varied here.
//!
//! Run: cargo test --manifest-path src-tauri/Cargo.toml --test onset_tail_sweep -- --nocapture
//! Smoke: SWEEP_SMOKE=1 ... (3 lateness values, 1 phrase)
#[allow(dead_code, reason = "This harness uses a subset of the production module")]
#[path = "../src/audio.rs"]
mod audio;
#[path = "../src/audio_publication.rs"]
mod audio_publication;
#[allow(dead_code, reason = "This harness uses a subset of the production module")]
#[path = "../src/audio_spool.rs"]
mod audio_spool;
#[path = "../src/normalization.rs"]
mod normalization;
#[allow(dead_code, reason = "This harness uses a subset of the production module")]
#[path = "../src/session_audio.rs"]
mod session_audio;
#[allow(dead_code, reason = "This harness uses a subset of the production module")]
#[path = "../src/storage.rs"]
mod storage;

use session_audio::{FLUSH_SAMPLES, PreRoll, SR, flush_padding, ms_to_samples, post_roll_cut};
use sherpa_onnx::{OnlineRecognizer, OnlineRecognizerConfig};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const DEFAULT_MODEL_DIR: &str = "/Users/harshitduggal/Library/Application Support/Superflow/Models/SherpaOnnx/sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-80ms-int8-2026-06-11";

fn model_dir() -> PathBuf {
    std::env::var("SUPERFLOW_MODEL_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(DEFAULT_MODEL_DIR))
}

fn checked_model_dir() -> PathBuf {
    let dir = model_dir();
    for name in [
        "encoder.int8.onnx",
        "decoder.int8.onnx",
        "joiner.int8.onnx",
        "tokens.txt",
    ] {
        let p = dir.join(name);
        let meta = fs::metadata(&p).unwrap_or_else(|_| {
            panic!(
                "BLOCKED-MODEL-MISSING: {} not found under {}",
                name,
                dir.display()
            )
        });
        assert!(
            meta.len() > 1_000_000 || name == "tokens.txt",
            "BLOCKED-MODEL-MISSING: {} truncated ({} bytes)",
            name,
            meta.len()
        );
    }
    dir
}

fn recognizer(root: &Path) -> OnlineRecognizer {
    // Mirrors inference.rs Engine::load ASR config exactly.
    let p = |name: &str| Some(root.join(name).to_string_lossy().into_owned());
    let mut cfg = OnlineRecognizerConfig::default();
    cfg.feat_config.sample_rate = 16000;
    cfg.feat_config.feature_dim = 80;
    cfg.model_config.transducer.encoder = p("encoder.int8.onnx");
    cfg.model_config.transducer.decoder = p("decoder.int8.onnx");
    cfg.model_config.transducer.joiner = p("joiner.int8.onnx");
    cfg.model_config.tokens = p("tokens.txt");
    cfg.model_config.num_threads = 4;
    cfg.model_config.provider = Some("cpu".into());
    cfg.enable_endpoint = false;
    cfg.decoding_method = Some("greedy_search".into());
    OnlineRecognizer::create(&cfg).expect("Nemotron initialization failed")
}

fn checked(cmd: &mut Command, what: &str) {
    assert!(
        cmd.status()
            .expect("fixture generator unavailable")
            .success(),
        "fixture generator failed: {what}"
    );
}

fn wav_samples(path: &Path) -> Vec<f32> {
    let bytes = fs::read(path).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let mut offset = 12;
    let mut data = None;
    while offset + 8 <= bytes.len() {
        let name = &bytes[offset..offset + 4];
        let len = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;
        assert!(len <= bytes.len() - offset, "invalid WAV chunk length");
        let block = &bytes[offset..offset + len];
        if name == b"data" {
            data = Some(block);
        }
        offset += len + (len % 2);
    }
    let data = data.expect("missing WAV payload");
    assert_eq!(data.len() % 2, 0);
    data.as_chunks::<2>().0.iter()
        .map(|v| i16::from_le_bytes([v[0], v[1]]) as f32 / 32768.)
        .collect()
}

fn say_clip(dir: &Path, tag: &str, phrase: &str) -> Vec<f32> {
    let aiff = dir.join(format!("{tag}.aiff"));
    let wav = dir.join(format!("{tag}.wav"));
    checked(Command::new("say").arg("-o").arg(&aiff).arg(phrase), "say");
    checked(
        Command::new("afconvert")
            .args(["-f", "WAVE", "-d", "LEI16@16000", "-c", "1"])
            .arg(&aiff)
            .arg(&wav),
        "afconvert",
    );
    wav_samples(&wav)
}

fn room_noise(n: usize, seed: &mut u64) -> Vec<f32> {
    (0..n)
        .map(|_| {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            ((*seed >> 40) as f32 / (1u64 << 24) as f32 - 1.0) * 0.0015 * 1.732_050_8
        })
        .collect()
}

/// (speech_start, speech_end) sample offsets by 10 ms frame RMS.
fn speech_bounds(samples: &[f32]) -> (usize, usize) {
    let frame = 160usize;
    let rms: Vec<f32> = samples
        .chunks(frame)
        .map(|f| (f.iter().map(|x| x * x).sum::<f32>() / f.len() as f32).sqrt())
        .collect();
    let peak = rms.iter().copied().fold(0f32, f32::max);
    let thresh = (peak * 0.08).max(0.002);
    let first = rms
        .iter()
        .position(|r| *r > thresh)
        .expect("no speech in clip");
    let last = rms
        .iter()
        .rposition(|r| *r > thresh)
        .expect("no speech in clip");
    (first * frame, ((last + 1) * frame).min(samples.len()))
}

fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Pipe {
    Before,
    After,
}

/// Streaming feed mirroring inference.rs recognize(): 2560-sample
/// chunks, decode while ready, then flush and finish.
fn recognize(asr: &OnlineRecognizer, samples: &[f32], pipe: Pipe) -> String {
    let stream = asr.create_stream();
    stream.set_option("language", "auto");
    for chunk in samples.chunks(2560) {
        stream.accept_waveform(16000, chunk);
        while asr.is_ready(&stream) {
            asr.decode(&stream);
        }
    }
    let pad: Vec<f32> = match pipe {
        Pipe::Before => vec![0.0; FLUSH_SAMPLES],
        Pipe::After => {
            let tail = &samples[samples.len().saturating_sub(16000)..];
            flush_padding(tail, FLUSH_SAMPLES)
        }
    };
    stream.accept_waveform(16000, &pad);
    stream.input_finished();
    while asr.is_ready(&stream) {
        asr.decode(&stream);
    }
    asr.get_result(&stream)
        .map(|r| r.text.trim().to_owned())
        .unwrap_or_default()
}

struct Timeline {
    conditioned: Vec<f32>,
    speech_start: usize,
    speech_end: usize,
}

fn timeline(dir: &Path, tag: &str, phrase: &str) -> Timeline {
    let clip = say_clip(dir, tag, phrase);
    let (cs, ce) = speech_bounds(&clip);
    let speech = &clip[cs..ce];
    let mut seed = 0xC0FF_EE12_3456_789A;
    let mut t = room_noise(ms_to_samples(2000.0), &mut seed);
    let start = t.len();
    t.extend_from_slice(speech);
    let end = t.len();
    t.extend(room_noise(ms_to_samples(1500.0), &mut seed));
    // Production conditioner + resampler at 16 kHz, whole timeline.
    let mut source = t;
    let mut conditioned = Vec::with_capacity(source.len());
    audio::Pipeline::new(16000.0).process(&mut source, 16000.0, &mut conditioned);
    assert_eq!(
        conditioned.len(),
        source.len(),
        "16k pipeline must be sample-exact"
    );
    // Bounds are unchanged positions; conditioner is causal samplewise
    // at equal rate, only gain/shape changes.
    Timeline {
        conditioned,
        speech_start: start,
        speech_end: end,
    }
}

fn expected_words(phrase: &str) -> Vec<String> {
    words_of(phrase)
}

#[test]
fn onset_tail_sweep() {
    let root = checked_model_dir();
    eprintln!("model_dir={}", root.display());
    let asr = recognizer(&root);
    let dir = std::env::temp_dir().join(format!("superflow-sweep-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let smoke = std::env::var("SWEEP_SMOKE").is_ok();

    let phrases: Vec<(&str, &str)> = if smoke {
        vec![("p1", "Zebra quantum plateau.")]
    } else {
        vec![
            ("p1", "Zebra quantum plateau."),
            ("p2", "Purple banjo sunset."),
        ]
    };
    let timelines: Vec<(String, Timeline)> = phrases
        .iter()
        .map(|(tag, phrase)| (phrase.to_string(), timeline(&dir, tag, phrase)))
        .collect();

    // Sanity: untruncated full clip, AFTER pipeline, must hear first+last.
    for (phrase, tl) in &timelines {
        let lo = tl.speech_start.saturating_sub(ms_to_samples(500.0));
        let hi = (tl.speech_end + ms_to_samples(1000.0)).min(tl.conditioned.len());
        let text = recognize(&asr, &tl.conditioned[lo..hi], Pipe::After);
        let words = words_of(&text);
        let exp = expected_words(phrase);
        eprintln!("sanity full-clip phrase={phrase:?} transcript={text:?}");
        assert!(
            words.contains(&exp[0]),
            "sanity AFTER missing first word {:?}: {text:?}",
            exp[0]
        );
        assert!(
            words.contains(exp.last().unwrap()),
            "sanity AFTER missing last word: {text:?}"
        );
    }

    // offset_ms = trigger - speech_onset (negative early, positive late).
    let lateness_values: Vec<i64> = if smoke {
        vec![-500, 0, 500, 800]
    } else {
        (-800..=800).step_by(50).collect()
    };
    // SWEEP_LEG=before|after runs one leg only (baseline-tree runs use
    // LEG=before: pure old-rules numbers from the frozen tree's code).
    let leg = std::env::var("SWEEP_LEG").unwrap_or_default();
    let run_before = leg != "after";
    let run_after = leg != "before";
    eprintln!("leg before={run_before} after={run_after}");
    // per lateness: [before_first, before_last, after_first, after_last, before_empty, after_empty], n phrases
    println!("offset_ms | BEFORE first last empty | AFTER first last empty | n");
    let (mut agg_bf, mut agg_af, mut agg_bl, mut agg_al, mut agg_be, mut agg_ae, mut total) =
        (0u32, 0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
    for &late in &lateness_values {
        let (mut bf, mut bl, mut af, mut al, mut be, mut ae) = (0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
        for (phrase, tl) in &timelines {
            let exp = expected_words(phrase);
            let first = exp[0].clone();
            let last = exp.last().unwrap().clone();
            // `late` is offset_ms (trigger - speech_onset). Signed
            // conversion done directly: ms_to_samples clamps negatives.
            let late_s = (late as f64 * SR as f64 / 1000.0).round() as i64;
            let trigger = (tl.speech_start as i64 + late_s).max(0) as usize;
            let ring_cap_start = trigger.saturating_sub(ms_to_samples(1600.0));
            // BEFORE: capture starts at trigger, drops at speech_end, zero flush.
            let mut before_text = String::new();
            let mut seg_ms = 0usize;
            let mut hang_ms = 0usize;
            if run_before {
                let before_audio = &tl.conditioned[trigger..tl.speech_end];
                before_text = recognize(&asr, before_audio, Pipe::Before);
            }
            // AFTER: production PreRoll segment at this trigger, live
            // to key-release (= speech_end) plus the post-roll hang.
            let mut after_text = String::new();
            if run_after {
                let mut ring = PreRoll::new();
                ring.push(&tl.conditioned[ring_cap_start..trigger]);
                let seg = ring.take_segment((late as f64).max(0.0)); // handler lateness = max(0, offset)
                let after_release = &tl.conditioned[tl.speech_end..];
                let hang = post_roll_cut(after_release);
                seg_ms = seg.len() * 1000 / SR;
                hang_ms = hang * 1000 / SR;
                let mut after_audio = seg;
                after_audio.extend_from_slice(&tl.conditioned[trigger..tl.speech_end]);
                after_audio.extend_from_slice(&after_release[..hang]);
                after_text = recognize(&asr, &after_audio, Pipe::After);
            }
            let (bw, aw) = (words_of(&before_text), words_of(&after_text));
            if run_before {
                if bw.contains(&first) {
                    bf += 1;
                }
                if bw.contains(&last) {
                    bl += 1;
                }
                if bw.is_empty() {
                    be += 1;
                }
            }
            if run_after {
                if aw.contains(&first) {
                    af += 1;
                }
                if aw.contains(&last) {
                    al += 1;
                }
                if aw.is_empty() {
                    ae += 1;
                }
            }
            eprintln!(
                "off={late} phrase={phrase:?} before={before_text:?} after={after_text:?} seg_ms={seg_ms} hang_ms={hang_ms}"
            );
        }
        let n = timelines.len() as u32;
        agg_bf += bf;
        agg_af += af;
        agg_bl += bl;
        agg_al += al;
        agg_be += be;
        agg_ae += ae;
        total += n;
        println!("{late:>5}       | {bf}/{n} {bl}/{n} {be}/{n} | {af}/{n} {al}/{n} {ae}/{n}");
    }
    let steps = lateness_values.len() as u32;
    println!(
        "AGGREGATE over {} steps x {} phrases: BEFORE first {agg_bf}/{total} last {agg_bl}/{total} empty {agg_be}/{total} | AFTER first {agg_af}/{total} last {agg_al}/{total} empty {agg_ae}/{total}",
        steps,
        timelines.len()
    );
    if run_before && run_after {
        assert!(
            agg_af >= agg_bf,
            "AFTER first-word recall regressed: {agg_af} < {agg_bf}"
        );
        assert!(
            agg_al >= agg_bl,
            "AFTER last-word recall regressed: {agg_al} < {agg_bl}"
        );
        if !smoke {
            // At the worst lateness (+800 ms) the old path starts mid-word;
            // the fixed path must recover the first word in aggregate.
            assert!(
                agg_af > agg_bf || agg_al > agg_bl,
                "sweep showed no boundary improvement at all (bf={agg_bf} af={agg_af} bl={agg_bl} al={agg_al})"
            );
        }
    }
    if run_before {
        assert!(
            agg_bf + agg_bl > 0,
            "BEFORE leg heard no first/last word at all; harness broken (bf={agg_bf} bl={agg_bl})"
        );
    }
    if run_after {
        assert!(
            agg_af + agg_al > 0,
            "AFTER leg heard no first/last word at all; harness broken (af={agg_af} al={agg_al})"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn back_to_back_sessions_no_leak() {
    let root = checked_model_dir();
    let asr = recognizer(&root);
    let dir = std::env::temp_dir().join(format!("superflow-b2b-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    // Timeline: noise | clip1 | 200ms gap | clip2 | noise. One shared
    // PreRoll across both sessions, exactly like the live tap.
    let c1 = say_clip(&dir, "b1", "Zebra quantum plateau.");
    let c2 = say_clip(&dir, "b2", "Purple banjo sunset.");
    let (a1, b1e) = speech_bounds(&c1);
    let (a2, b2e) = speech_bounds(&c2);
    let mut seed = 0xB2B2_1234_5678_9ABC;
    let mut t = room_noise(ms_to_samples(800.0), &mut seed);
    let s1_start = t.len();
    t.extend_from_slice(&c1[a1..b1e]);
    let s1_end = t.len();
    t.extend(room_noise(ms_to_samples(200.0), &mut seed));
    let s2_start = t.len();
    t.extend_from_slice(&c2[a2..b2e]);
    let s2_end = t.len();
    t.extend(room_noise(ms_to_samples(1200.0), &mut seed));
    let mut source = t;
    let mut tl3 = Vec::with_capacity(source.len());
    audio::Pipeline::new(16000.0).process(&mut source, 16000.0, &mut tl3);
    let tl = tl3;

    let mut ring = PreRoll::new();
    // Idle until trigger1 (on time), session 1.
    ring.push(&tl[..s1_start]);
    let seg1 = ring.take_segment(0.0);
    // Trigger2 fires 100 ms after clip2 starts: only 300 ms after
    // key-release1, i.e. DURING session1's post-roll hang. Production
    // semantics simulated here: the re-trigger force-finishes
    // session1 (hang cut at trig2) and the hang audio
    // [s1_end..trig2] was dual-written to the ring, so session2
    // backtracks into it and keeps clip2's onset, while session1's
    // own words stay behind the 200 ms silence gap (no leak).
    let trig2 = s2_start + ms_to_samples(100.0);
    let hang1 = post_roll_cut(&tl[s1_end..]).min(trig2 - s1_end);
    let mut audio1 = seg1;
    audio1.extend_from_slice(&tl[s1_start..s1_end]);
    audio1.extend_from_slice(&tl[s1_end..s1_end + hang1]);
    let text1 = recognize(&asr, &audio1, Pipe::After);
    ring.push(&tl[s1_end..trig2]);
    let seg2 = ring.take_segment(100.0);
    let hang2 = post_roll_cut(&tl[s2_end..]);
    let seg2_ms = seg2.len() * 1000 / SR;
    let mut audio2 = seg2;
    audio2.extend_from_slice(&tl[trig2..s2_end]);
    audio2.extend_from_slice(&tl[s2_end..s2_end + hang2]);
    let text2 = recognize(&asr, &audio2, Pipe::After);
    eprintln!(
        "b2b session1={text1:?} session2={text2:?} seg2_ms={} hang1_ms={} hang2_ms={}",
        seg2_ms,
        hang1 * 1000 / SR,
        hang2 * 1000 / SR
    );
    let w1 = words_of(&text1);
    let w2 = words_of(&text2);
    assert!(
        w1.contains(&"zebra".to_string()) && w1.contains(&"plateau".to_string()),
        "session1 lost words: {text1:?}"
    );
    assert!(
        w2.contains(&"purple".to_string()) && w2.contains(&"sunset".to_string()),
        "session2 lost words: {text2:?}"
    );
    assert!(
        !w2.contains(&"plateau".to_string()),
        "LEAK: session2 heard session1 last word: {text2:?}"
    );
    assert!(
        !w2.contains(&"zebra".to_string()),
        "LEAK: session2 heard session1 first word: {text2:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Flush pad A/B on IDENTICAL audio: same truncated timeline fed to
/// the recognizer with old hard-zero flush vs production noise-floor
/// dither flush (`flush_padding`). Cuts at speech_end+0/-150/-300 ms
/// (key-release cutting into the last word's tail). Counts last-word
/// recall and empties per cut; AFTER must not regress vs BEFORE.
#[test]
fn flush_pad_ab() {
    let root = checked_model_dir();
    let asr = recognizer(&root);
    let dir = std::env::temp_dir().join(format!("superflow-padab-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let phrases = [
        ("p1", "Zebra quantum plateau."),
        ("p2", "Purple banjo sunset."),
    ];
    let timelines: Vec<(String, Timeline)> = phrases
        .iter()
        .map(|(tag, phrase)| (phrase.to_string(), timeline(&dir, tag, phrase)))
        .collect();
    println!("cut_ms | BEFORE last empty | AFTER last empty | n");
    let (mut agg_bl, mut agg_al, mut agg_be, mut agg_ae, mut total) =
        (0u32, 0u32, 0u32, 0u32, 0u32);
    for &cut in &[0i64, -150, -300] {
        let (mut bl, mut al, mut be, mut ae) = (0u32, 0u32, 0u32, 0u32);
        for (phrase, tl) in &timelines {
            let exp = expected_words(phrase);
            let last = exp.last().unwrap().clone();
            let lo = tl.speech_start.saturating_sub(ms_to_samples(500.0));
            let hi = ((tl.speech_end as i64 + ms_to_samples(cut as f64) as i64)
                .max(lo as i64 + 1600) as usize)
                .min(tl.conditioned.len());
            let audio = &tl.conditioned[lo..hi];
            let before_text = recognize(&asr, audio, Pipe::Before);
            let after_text = recognize(&asr, audio, Pipe::After);
            let (bw, aw) = (words_of(&before_text), words_of(&after_text));
            if bw.contains(&last) {
                bl += 1;
            }
            if bw.is_empty() {
                be += 1;
            }
            if aw.contains(&last) {
                al += 1;
            }
            if aw.is_empty() {
                ae += 1;
            }
            eprintln!(
                "PAD cut={cut} phrase={phrase:?} before={before_text:?} after={after_text:?}"
            );
        }
        let n = timelines.len() as u32;
        agg_bl += bl;
        agg_al += al;
        agg_be += be;
        agg_ae += ae;
        total += n;
        println!("{cut:>6}   | {bl}/{n} {be}/{n} | {al}/{n} {ae}/{n}");
    }
    println!(
        "PAD AGGREGATE: BEFORE last {agg_bl}/{total} empty {agg_be}/{total} | AFTER last {agg_al}/{total} empty {agg_ae}/{total}"
    );
    assert!(
        agg_al >= agg_bl,
        "noise-floor flush regressed last-word recall: {agg_al} < {agg_bl}"
    );
    // The pad itself must be non-zero dither, never hard zeros.
    let pad = flush_padding(&[0.001f32; 16000], FLUSH_SAMPLES);
    assert!(pad.iter().any(|x| *x != 0.0), "flush pad is all zeros");
    let _ = fs::remove_dir_all(&dir);
}

/// Targeted late-trigger AFTER-leg experiment (PAD sizing). Offsets
/// +200..+800 ms (trigger after speech onset) x2 phrases, AFTER
/// pipeline only, production `take_segment` with current PAD_MS.
/// PAD40 v2 baseline at these offsets: first 0/14, last 14/14
/// (sweep-full-v2.log). Asserts last-word holds; prints first-word
/// counts for the PAD comparison (no first-word assert: at +800 the
/// 800 ms cap leaves no leading tone by construction).
#[test]
fn late_trigger_after() {
    let root = checked_model_dir();
    let asr = recognizer(&root);
    let dir = std::env::temp_dir().join(format!("superflow-late-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let phrases = [
        ("p1", "Zebra quantum plateau."),
        ("p2", "Purple banjo sunset."),
    ];
    let timelines: Vec<(String, Timeline)> = phrases
        .iter()
        .map(|(tag, phrase)| (phrase.to_string(), timeline(&dir, tag, phrase)))
        .collect();
    println!("offset_ms | AFTER first last empty | n");
    let (mut agg_f, mut agg_l, mut agg_e, mut total) = (0u32, 0u32, 0u32, 0u32);
    for &off in &[200i64, 300, 400, 500, 600, 700, 800] {
        let (mut f, mut l, mut e) = (0u32, 0u32, 0u32);
        for (phrase, tl) in &timelines {
            let exp = expected_words(phrase);
            let first = exp[0].clone();
            let last = exp.last().unwrap().clone();
            let off_s = (off as f64 * SR as f64 / 1000.0).round() as i64;
            let trigger = (tl.speech_start as i64 + off_s).max(0) as usize;
            let ring_cap_start = trigger.saturating_sub(ms_to_samples(1600.0));
            let mut ring = PreRoll::new();
            ring.push(&tl.conditioned[ring_cap_start..trigger]);
            let seg = ring.take_segment(off as f64);
            let after_release = &tl.conditioned[tl.speech_end..];
            let hang = post_roll_cut(after_release);
            let seg_ms = seg.len() * 1000 / SR;
            let mut audio = seg;
            audio.extend_from_slice(&tl.conditioned[trigger..tl.speech_end]);
            audio.extend_from_slice(&after_release[..hang]);
            let text = recognize(&asr, &audio, Pipe::After);
            let w = words_of(&text);
            if w.contains(&first) {
                f += 1;
            }
            if w.contains(&last) {
                l += 1;
            }
            if w.is_empty() {
                e += 1;
            }
            eprintln!(
                "LATE off={off} phrase={phrase:?} after={text:?} seg_ms={seg_ms} hang_ms={}",
                hang * 1000 / SR
            );
        }
        let n = timelines.len() as u32;
        agg_f += f;
        agg_l += l;
        agg_e += e;
        total += n;
        println!("{off:>5}     | {f}/{n} {l}/{n} {e}/{n}");
    }
    println!(
        "LATE AGGREGATE: AFTER first {agg_f}/{total} last {agg_l}/{total} empty {agg_e}/{total} (PAD_MS={})",
        session_audio::PAD_MS
    );
    assert_eq!(
        agg_l, total,
        "last word lost at some late offset: {agg_l}/{total}"
    );
    let _ = fs::remove_dir_all(&dir);
}
