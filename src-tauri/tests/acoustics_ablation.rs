//! Problem-3 acoustics ablation through the production Rust path.
//! Heavy + needs the real model: run explicitly, never in default `cargo test`:
//!   cargo test --release --manifest-path src-tauri/Cargo.toml --test acoustics_ablation -- --ignored --nocapture
//! Env: SUPERFLOW_ASR_MODEL_DIR (default: the installed Nemotron dir),
//!      SUPERFLOW_ABLATION_SMOKE=1 (subset), SUPERFLOW_ABLATION_OUT=<json path>.
//! Degradations are harness-side simulations only; they never enter the shipping path.
//! ASR uses the exact OnlineRecognizer config + streaming pattern of inference.rs
//! (Engine::load also needs silero/s1, absent from the model dir, so it is not used).
#[allow(dead_code, reason = "This harness uses a subset of the production module")]
#[path = "../src/audio.rs"]
mod audio;
use sherpa_onnx::{OnlineRecognizer, OnlineRecognizerConfig};
use std::path::{Path, PathBuf};
use std::process::Command;

const DEFAULT_MODEL_DIR: &str = "/Users/harshitduggal/Library/Application Support/Superflow/Models/SherpaOnnx/sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-80ms-int8-2026-06-11";
const SRC_RATE: usize = 48000;
const SENTENCES: &[(&str, &str)] = &[
    (
        "Samantha",
        "The blue notebook is on the desk near the window.",
    ),
    (
        "Samantha",
        "Please send the invoice to Maria before lunch tomorrow.",
    ),
    (
        "Samantha",
        "We should review the budget together on Friday afternoon.",
    ),
    (
        "Samantha",
        "The meeting moved to a smaller room across the hall.",
    ),
    (
        "Samantha",
        "Remember to water the plants while I am away next week.",
    ),
    (
        "Daniel",
        "She bravely packed the fragile glasses into the wooden crate.",
    ),
    (
        "Daniel",
        "The quick brown fox outran the lazy dog near the river bank.",
    ),
];

fn checked(cmd: &mut Command) {
    assert!(
        cmd.status()
            .expect("fixture generator unavailable")
            .success(),
        "fixture generator failed: {cmd:?}"
    );
}
fn read_wav_i16(path: &Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");
    let mut offset = 12usize;
    let mut data: Option<&[u8]> = None;
    while offset + 8 <= bytes.len() {
        let name = &bytes[offset..offset + 4];
        let len = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;
        let block = &bytes[offset..offset + len];
        if name == b"fmt " {
            assert_eq!(
                u32::from_le_bytes(block[4..8].try_into().unwrap()),
                SRC_RATE as u32
            );
        }
        if name == b"data" {
            data = Some(block);
        }
        offset += len + (len % 2);
    }
    let data = data.expect("missing WAV payload");
    data.as_chunks::<2>().0.iter()
        .map(|v| i16::from_le_bytes([v[0], v[1]]) as f32 / 32768.)
        .collect()
}
fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}
fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0f32, |m, v| m.max(v.abs()))
}

// Deterministic xorshift noise, harness-side only.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % 200000) as f32 / 100000. - 1.
    }
}
fn fan_noise(n: usize, seed: u64) -> Vec<f32> {
    let mut rng = Rng(seed | 1);
    let mut lp = 0f32;
    (0..n)
        .map(|i| {
            let w = rng.next();
            lp += 0.08 * (w - lp); // fan-like lowpassed noise
            let t = i as f32 / SRC_RATE as f32;
            lp * 1.4
                + 0.25 * (2. * std::f32::consts::PI * 100. * t).sin()
                + 0.12 * (2. * std::f32::consts::PI * 200. * t).sin()
        })
        .collect()
}
#[derive(Clone, Copy, PartialEq)]
enum Cond {
    Clean,
    Quiet,
    LoudUnclipped,
    LoudClipped,
    Rumble,
    Snr30,
    Snr20,
    Snr15,
    Snr10,
    Snr5,
    Snr0,
    Far,
}
const CONDS: &[Cond] = &[
    Cond::Clean,
    Cond::Quiet,
    Cond::LoudUnclipped,
    Cond::LoudClipped,
    Cond::Rumble,
    Cond::Snr30,
    Cond::Snr20,
    Cond::Snr15,
    Cond::Snr10,
    Cond::Snr5,
    Cond::Snr0,
    Cond::Far,
];
impl Cond {
    fn name(self) -> &'static str {
        match self {
            Cond::Clean => "clean",
            Cond::Quiet => "quiet",
            Cond::LoudUnclipped => "loud_unclipped",
            Cond::LoudClipped => "loud_clipped",
            Cond::Rumble => "rumble",
            Cond::Snr30 => "snr30",
            Cond::Snr20 => "snr20",
            Cond::Snr15 => "snr15",
            Cond::Snr10 => "snr10",
            Cond::Snr5 => "snr5",
            Cond::Snr0 => "snr0",
            Cond::Far => "far",
        }
    }
}
fn degrade(clean: &[f32], c: Cond, seed: u64) -> Vec<f32> {
    let sr = rms(clean);
    let pk = peak(clean).max(1e-9);
    match c {
        Cond::Clean => clean.to_vec(),
        Cond::Quiet => clean.iter().map(|v| v * 0.06).collect(),
        Cond::LoudUnclipped => {
            let g = 0.85 / pk;
            clean.iter().map(|v| v * g).collect()
        }
        Cond::LoudClipped => {
            let g = 2.8 / pk;
            clean.iter().map(|v| (v * g).clamp(-1., 1.)).collect()
        }
        Cond::Rumble => {
            let target = sr * 10f32.powf(-12. / 20.);
            let mut r: Vec<f32> = (0..clean.len())
                .map(|i| {
                    let t = i as f32 / SRC_RATE as f32;
                    ((2. * std::f32::consts::PI * 50. * t).sin() * 0.8
                        + (2. * std::f32::consts::PI * 120. * t).sin() * 0.45)
                        * (0.75 + 0.25 * (2. * std::f32::consts::PI * 0.4 * t).sin())
                })
                .collect();
            let s = target / rms(&r).max(1e-9);
            r.iter_mut().for_each(|v| *v *= s);
            clean.iter().zip(&r).map(|(a, b)| a + b).collect()
        }
        Cond::Snr30 | Cond::Snr20 | Cond::Snr15 | Cond::Snr10 | Cond::Snr5 | Cond::Snr0 => {
            let db = match c {
                Cond::Snr30 => 30.,
                Cond::Snr20 => 20.,
                Cond::Snr15 => 15.,
                Cond::Snr10 => 10.,
                Cond::Snr5 => 5.,
                _ => 0.,
            };
            let noise = fan_noise(clean.len(), seed);
            let s = sr * 10f32.powf(-db / 20.) / rms(&noise).max(1e-9);
            clean.iter().zip(&noise).map(|(a, b)| a + b * s).collect()
        }
        Cond::Far => {
            let taps = [(0usize, 0.55f32), (1776, 0.35), (3984, 0.22), (7152, 0.13)];
            (0..clean.len())
                .map(|i| {
                    let mut y: f32 = taps
                        .iter()
                        .map(|(d, g)| if i >= *d { clean[i - d] * g } else { 0. })
                        .sum();
                    y *= 0.28; // ~-11 dB distance attenuation before norm below
                    y
                })
                .collect()
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Raw,
    Hpf,
    Leveler,
    Limiter,
    Full,
    UttNorm,
}
const STAGES: &[Stage] = &[
    Stage::Raw,
    Stage::Hpf,
    Stage::Leveler,
    Stage::Limiter,
    Stage::Full,
    Stage::UttNorm,
];
impl Stage {
    fn name(self) -> &'static str {
        match self {
            Stage::Raw => "raw",
            Stage::Hpf => "hpf",
            Stage::Leveler => "leveler",
            Stage::Limiter => "limiter",
            Stage::Full => "full",
            Stage::UttNorm => "utt_norm",
        }
    }
}
fn run_stage(stage: Stage, input: &[f32]) -> Vec<f32> {
    if stage == Stage::UttNorm {
        // Exploratory harness-only stage: non-causal whole-utterance peak
        // normalization after the full production chain. Not shipping unless
        // it wins and a production insertion point exists.
        let mut v = run_stage(Stage::Full, input);
        let pk = peak(&v);
        if pk > 1e-9 && pk < audio::LIMIT_CEILING {
            let g = audio::LIMIT_CEILING / pk;
            v.iter_mut().for_each(|x| *x *= g);
        }
        return v;
    }
    let mut out: Vec<f32> = Vec::with_capacity(input.len() / 3);
    match stage {
        Stage::Raw => {
            let mut r = audio::Resampler::new(SRC_RATE as f64);
            for chunk in input.chunks(1024) {
                r.append(chunk, &mut out);
            }
        }
        Stage::Hpf => {
            let mut hp = audio::HighPass::new(SRC_RATE as f64, audio::HPF_HZ);
            let mut r = audio::Resampler::new(SRC_RATE as f64);
            for chunk in input.chunks(1024) {
                let mut v = chunk.to_vec();
                hp.process(&mut v);
                r.append(&v, &mut out);
            }
        }
        Stage::Leveler | Stage::Limiter => {
            let mut c = audio::Conditioner::default();
            let mut r = audio::Resampler::new(SRC_RATE as f64);
            let mut lim = audio::Limiter::new();
            for chunk in input.chunks(1024) {
                let mut v = chunk.to_vec();
                c.process(&mut v, SRC_RATE as f64);
                if stage == Stage::Limiter {
                    let mut tmp: Vec<f32> = Vec::new();
                    r.append(&v, &mut tmp);
                    lim.process(&mut tmp);
                    out.extend(tmp);
                } else {
                    r.append(&v, &mut out);
                }
            }
        }
        Stage::Full => {
            let mut p = audio::Pipeline::new(SRC_RATE as f64);
            for chunk in input.chunks(1024) {
                let mut v = chunk.to_vec();
                let mut o: Vec<f32> = Vec::new();
                p.process(&mut v, SRC_RATE as f64, &mut o);
                out.extend(o);
            }
        }
        Stage::UttNorm => unreachable!(),
    }
    out
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}
fn edit(a: &[String], b: &[String]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1)
                .min(cur[j - 1] + 1)
                .min(prev[j - 1] + if a[i - 1] == b[j - 1] { 0 } else { 1 });
        }
        prev = cur;
    }
    prev[b.len()]
}
struct Agg {
    errs: usize,
    ref_words: usize,
    first_hit: usize,
    last_hit: usize,
    empty: usize,
    n: usize,
}
impl Agg {
    fn add(&mut self, reff: &[String], hyp: &[String]) {
        self.errs += edit(reff, hyp);
        self.ref_words += reff.len();
        self.n += 1;
        if hyp.is_empty() {
            self.empty += 1;
            return;
        }
        if hyp[..hyp.len().min(2)].iter().any(|w| w == &reff[0]) {
            self.first_hit += 1;
        }
        if hyp[hyp.len().saturating_sub(2)..]
            .iter()
            .any(|w| w == reff.last().unwrap())
        {
            self.last_hit += 1;
        }
    }
}

fn recognizer(model: &Path) -> OnlineRecognizer {
    let p = |n: &str| Some(model.join(n).to_string_lossy().into_owned());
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
    OnlineRecognizer::create(&cfg).expect("BLOCKED-MODEL: recognizer create failed")
}
fn recognize(asr: &OnlineRecognizer, samples: &[f32]) -> String {
    let stream = asr.create_stream();
    stream.set_option("language", "auto");
    for chunk in samples.chunks(2560) {
        stream.accept_waveform(16000, chunk);
        while asr.is_ready(&stream) {
            asr.decode(&stream);
        }
    }
    stream.accept_waveform(16000, &[0.0; 4800]);
    stream.input_finished();
    while asr.is_ready(&stream) {
        asr.decode(&stream);
    }
    asr.get_result(&stream)
        .map(|r| r.text.trim().to_owned())
        .unwrap_or_default()
}

#[test]
#[ignore = "requires real model + macOS say; run with --ignored --nocapture"]
fn acoustics_ablation() {
    let model = PathBuf::from(
        std::env::var("SUPERFLOW_ASR_MODEL_DIR").unwrap_or_else(|_| DEFAULT_MODEL_DIR.into()),
    );
    for (f, min) in [
        ("encoder.int8.onnx", 100_000_000u64),
        ("decoder.int8.onnx", 1_000_000),
        ("joiner.int8.onnx", 1_000_000),
        ("tokens.txt", 10_000),
    ] {
        let m = std::fs::metadata(model.join(f))
            .unwrap_or_else(|_| panic!("BLOCKED-MODEL-MISSING: {}", model.display()))
            .len();
        assert!(m >= min, "BLOCKED-MODEL-MISSING: {f} is {m} bytes");
    }
    let smoke = std::env::var("SUPERFLOW_ABLATION_SMOKE").is_ok();
    let root = std::env::temp_dir().join(format!("superflow-acoustics-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    // Full grid: 5 utterances (4 Samantha + 1 Daniel) — stated n wherever numbers are quoted.
    let sentences: Vec<(&str, &str)> = if smoke {
        SENTENCES[..2].to_vec()
    } else {
        vec![
            SENTENCES[0],
            SENTENCES[1],
            SENTENCES[2],
            SENTENCES[3],
            SENTENCES[5],
        ]
    };
    let conds: Vec<Cond> = if smoke {
        vec![Cond::Clean, Cond::LoudClipped, Cond::Snr10]
    } else if let Ok(list) = std::env::var("SUPERFLOW_ABLATION_CONDS") {
        // Clean-state reruns target affected conditions only, e.g. "rumble,quiet".
        CONDS
            .iter()
            .copied()
            .filter(|c| list.split(',').any(|n| n == c.name()))
            .collect()
    } else {
        CONDS.to_vec()
    };
    let mut corpus: Vec<(String, Vec<f32>)> = Vec::new();
    for (i, (voice, text)) in sentences.iter().enumerate() {
        let aiff = root.join(format!("u{i}.aiff"));
        let wav = root.join(format!("u{i}.wav"));
        checked(
            Command::new("say")
                .arg("-v")
                .arg(voice)
                .arg("-o")
                .arg(&aiff)
                .arg(text),
        );
        checked(
            Command::new("afconvert")
                .args(["-f", "WAVE", "-d", "LEI16@48000", "-c", "1"])
                .arg(&aiff)
                .arg(&wav),
        );
        corpus.push((text.to_string(), read_wav_i16(&wav)));
    }
    // Wiring proof: the production Pipeline must be bit-identical to the
    // leveler+limiter stage composition on the same degraded input.
    let probe = degrade(&corpus[0].1, Cond::LoudClipped, 999);
    assert_eq!(
        run_stage(Stage::Limiter, &probe),
        run_stage(Stage::Full, &probe),
        "Pipeline != leveler+limiter composition"
    );
    println!("WIRING full==limiter OK");
    let asr = recognizer(&model);
    let t0 = std::time::Instant::now();
    let mut rows = Vec::new();
    let mut detail = Vec::new();
    for c in &conds {
        for s in STAGES {
            // Exploratory utterance-norm stage only where a level boost could
            // plausibly matter; the five required stages run on every condition.
            if *s == Stage::UttNorm && !matches!(c, Cond::Clean | Cond::Quiet | Cond::Far) {
                continue;
            }
            let mut agg = Agg {
                errs: 0,
                ref_words: 0,
                first_hit: 0,
                last_hit: 0,
                empty: 0,
                n: 0,
            };
            for (ui, (text, clean)) in corpus.iter().enumerate() {
                let degraded = degrade(clean, *c, 7919 * (ui as u64 + 1) + 13);
                let pcm = run_stage(*s, &degraded);
                let hyp = recognize(&asr, &pcm);
                let (r, h) = (words(text), words(&hyp));
                agg.add(&r, &h);
                detail.push(serde_json::json!({"cond": c.name(), "stage": s.name(), "utt": ui, "ref": text, "hyp": hyp, "peak_out": peak(&pcm)}));
            }
            let wer = agg.errs as f64 / agg.ref_words.max(1) as f64;
            println!(
                "RESULT cond={} stage={} n={} wer={:.4} first@{:.2} last@{:.2} empty={}",
                c.name(),
                s.name(),
                agg.n,
                wer,
                agg.first_hit as f64 / agg.n.max(1) as f64,
                agg.last_hit as f64 / agg.n.max(1) as f64,
                agg.empty
            );
            rows.push(serde_json::json!({"cond": c.name(), "stage": s.name(), "n": agg.n, "ref_words": agg.ref_words, "errs": agg.errs, "wer": wer, "first_hit": agg.first_hit, "last_hit": agg.last_hit, "empty": agg.empty}));
        }
    }
    println!(
        "ABLATION elapsed_ms={} runs={}",
        t0.elapsed().as_millis(),
        rows.len() * corpus.len()
    );
    let out = std::env::var("SUPERFLOW_ABLATION_OUT")
        .unwrap_or_else(|_| "/tmp/superflow-acoustics-ablation.json".into());
    std::fs::write(
        &out,
        serde_json::json!({"rows": rows, "detail": detail}).to_string(),
    )
    .unwrap();
    println!("ABLATION_JSON {out}");
}
