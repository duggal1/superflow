//! Problem 2 harness: whispered/very quiet speech vs the production conditioner + Nemotron.
//!
//! Real model only (never downloads). Point SUPERFLOW_MODEL_DIR at a directory containing
//! encoder.int8.onnx / decoder.int8.onnx / joiner.int8.onnx / tokens.txt, or rely on the
//! default installed-model path below. If the model is absent the test prints SKIP and
//! returns — it never fabricates a pass from a missing model.
//!
//! Corpus: macOS `say` speech (known transcripts), scaled so whole-clip speech RMS hits
//! -20/-30/-40/-50 dBFS, over a continuous low noise floor at -55 dBFS RMS (room tone a
//! whisperer would be recorded against). Three paths per clip:
//!   raw     — scaled audio straight to ASR (no conditioner gain)
//!   pipeline— production `audio::Pipeline` (the unit under fix)
//!   oracle  — diagnostic upper bound: whole-utterance gain to -21 dBFS RMS, cap +36 dB
//! Plus noise-floor-only controls through raw and pipeline (hallucination check).
//!
//! Reports per level: non-empty rate, first-word recall, WER. Set
//! SUPERFLOW_WHISPER_STRICT=1 to turn the observed-after thresholds into hard asserts.
//! Scaled voiced `say` speech is NOT true whisper (no aperiodic vocal-fold-free segments);
//! it isolates the level/normalization failure. See reports/problem2-whisper-*.md.
#[allow(dead_code, reason = "This harness uses a subset of the production module")]
#[path = "../src/audio.rs"]
mod audio;
use sherpa_onnx::{OnlineRecognizer, OnlineRecognizerConfig};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const MODEL_DIR_DEFAULT: &str = "/Users/harshitduggal/Library/Application Support/Superflow/Models/SherpaOnnx/sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-80ms-int8-2026-06-11";
const SENTENCES: &[&str] = &[
    "The blue notebook is on the desk near the window.",
    "Please send the invoice to Maria before lunch tomorrow.",
    "We should deploy the fix on Friday morning after testing.",
    "My meeting with Doctor Patel moved to three thirty this afternoon.",
    "The quick brown fox jumps over the lazy dog near the river.",
];
const LEVELS_DB: [f64; 4] = [-20., -30., -40., -50.];
const NOISE_DBFS: f64 = -55.;

fn checked(cmd: &mut Command) {
    assert!(
        cmd.status()
            .expect("system audio tool unavailable")
            .success(),
        "fixture generator failed: {cmd:?}"
    )
}
fn wav_samples(path: &Path) -> Vec<f32> {
    let bytes = fs::read(path).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let mut off = 12;
    let mut data = None;
    let mut ok = false;
    while off + 8 <= bytes.len() {
        let name = &bytes[off..off + 4];
        let len = u32::from_le_bytes(bytes[off + 4..off + 8].try_into().unwrap()) as usize;
        off += 8;
        let block = &bytes[off..off + len];
        if name == b"fmt " {
            assert_eq!(u16::from_le_bytes(block[..2].try_into().unwrap()), 1);
            assert_eq!(u16::from_le_bytes(block[2..4].try_into().unwrap()), 1);
            assert_eq!(u32::from_le_bytes(block[4..8].try_into().unwrap()), 16000);
            ok = true;
        }
        if name == b"data" {
            data = Some(block)
        }
        off += len + (len % 2);
    }
    assert!(ok, "no fmt chunk");
    let data = data.expect("missing data chunk");
    data.as_chunks::<2>().0.iter()
        .map(|v| i16::from_le_bytes([v[0], v[1]]) as f32 / 32768.)
        .collect()
}
fn rms(xs: &[f32]) -> f64 {
    if xs.is_empty() {
        0.
    } else {
        (xs.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / xs.len() as f64).sqrt()
    }
}
/// Deterministic xorshift white noise at an exact RMS (dBFS).
fn noise(n: usize, dbfs: f64) -> Vec<f32> {
    let target = 10f64.powf(dbfs / 20.);
    let mut s: u64 = 0x9E3779B97F4A7C15;
    let mut v = Vec::with_capacity(n);
    for _ in 0..n {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        v.push(((s >> 40) as f32 / 8388608.) - 1.);
    }
    let r = rms(&v);
    v.iter().map(|x| (*x as f64 / r * target) as f32).collect()
}
fn recognizer(root: &Path) -> OnlineRecognizer {
    let p = |n: &str| Some(root.join(n).to_string_lossy().into_owned());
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
    let asr = OnlineRecognizer::create(&cfg).expect("Nemotron initialization failed");
    // Same warm-up as inference.rs Engine::load.
    let warm = asr.create_stream();
    warm.accept_waveform(16000, &[0.0; 16000]);
    warm.input_finished();
    while asr.is_ready(&warm) {
        asr.decode(&warm)
    }
    asr
}
/// Same streaming shape as inference.rs `recognize`: <=2560-sample chunks, 4800 zero flush.
fn transcribe(asr: &OnlineRecognizer, samples: &[f32]) -> String {
    let stream = asr.create_stream();
    stream.set_option("language", "auto");
    for chunk in samples.chunks(2560) {
        stream.accept_waveform(16000, chunk);
        while asr.is_ready(&stream) {
            asr.decode(&stream)
        }
    }
    stream.accept_waveform(16000, &[0.0; 4800]);
    stream.input_finished();
    while asr.is_ready(&stream) {
        asr.decode(&stream)
    }
    asr.get_result(&stream)
        .map(|r| r.text.trim().to_owned())
        .unwrap_or_default()
}
fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}
fn wer(refv: &[String], hyp: &[String]) -> f64 {
    if refv.is_empty() {
        return if hyp.is_empty() { 0. } else { hyp.len() as f64 };
    }
    let mut prev: Vec<usize> = (0..=hyp.len()).collect();
    for i in 1..=refv.len() {
        let mut cur = vec![i];
        for j in 1..=hyp.len() {
            cur.push(
                (prev[j] + 1)
                    .min(cur[j - 1] + 1)
                    .min(prev[j - 1] + if refv[i - 1] == hyp[j - 1] { 0 } else { 1 }),
            )
        }
        prev = cur;
    }
    prev[hyp.len()] as f64 / refv.len() as f64
}
fn pipeline(samples: &[f32]) -> Vec<f32> {
    let mut pipe = audio::Pipeline::new(16000.);
    let mut buf = samples.to_vec();
    let mut out = Vec::with_capacity(buf.len());
    pipe.process(&mut buf, 16000., &mut out);
    out
}
#[derive(Default, Clone)]
struct Acc {
    nonempty: usize,
    first_ok: usize,
    wer_sum: f64,
    n: usize,
    texts: Vec<String>,
}
impl Acc {
    fn add(&mut self, refv: &[String], hyp: &str) {
        self.n += 1;
        let h = words(hyp);
        if !h.is_empty() {
            self.nonempty += 1;
            if !refv.is_empty() && h[0] == refv[0] {
                self.first_ok += 1;
            }
        }
        self.wer_sum += wer(refv, &h);
        self.texts.push(hyp.to_owned());
    }
    fn line(&self, label: &str) -> String {
        if self.n == 0 {
            return format!("{label:>18} n=0");
        }
        format!(
            "{label:>18} n={} nonempty={:.0}% firstword={:.0}% WER={:.2}",
            self.n,
            100. * self.nonempty as f64 / self.n as f64,
            100. * self.first_ok as f64 / self.n as f64,
            self.wer_sum / self.n as f64
        )
    }
}

#[test]
#[ignore = "heavy: needs the real downloaded Nemotron model + macOS say; run explicitly with --ignored (see header)"]
fn whisper_levels_report() {
    let root: PathBuf = std::env::var("SUPERFLOW_MODEL_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(MODEL_DIR_DEFAULT));
    if !root.join("encoder.int8.onnx").exists() {
        eprintln!(
            "SKIP whisper_acceptance: real model not found at {} (set SUPERFLOW_MODEL_DIR)",
            root.display()
        );
        return;
    }
    let work = std::env::temp_dir().join(format!("superflow-whisper-{}", std::process::id()));
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).unwrap();
    struct Clean(PathBuf);
    impl Drop for Clean {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _clean = Clean(work.clone());
    // Corpus: say -> 16 kHz mono WAV, RMS-normalized sources.
    let mut sources: Vec<(String, Vec<f32>)> = Vec::new();
    for (i, text) in SENTENCES.iter().enumerate() {
        let aiff = work.join(format!("s{i}.aiff"));
        let wav = work.join(format!("s{i}.wav"));
        checked(Command::new("say").arg("-o").arg(&aiff).arg(text));
        checked(
            Command::new("afconvert")
                .args(["-f", "WAVE", "-d", "LEI16@16000", "-c", "1"])
                .arg(&aiff)
                .arg(&wav),
        );
        sources.push((text.to_string(), wav_samples(&wav)));
    }
    let asr = recognizer(&root);
    let strict = std::env::var("SUPERFLOW_WHISPER_STRICT").is_ok();
    // AFTER reruns may decode only the pipeline path (raw/oracle do not involve the
    // conditioner and are already measured in the BEFORE baseline): set e.g. =pipeline.
    let pipeline_only = std::env::var("SUPERFLOW_WHISPER_PATHS")
        .map(|v| v.contains("pipeline") && !v.contains("raw") && !v.contains("oracle"))
        .unwrap_or(false);
    let nz = noise(16000 * 8, NOISE_DBFS); // 8 s reusable room-tone buffer
    println!("=== whisper harness: model={} ===", root.display());
    println!(
        "levels are whole-clip speech RMS dBFS over {:.0} dBFS RMS continuous noise",
        NOISE_DBFS
    );
    let mut table: Vec<(String, Acc)> = Vec::new();
    let levels: Vec<f64> = std::env::var("SUPERFLOW_WHISPER_LEVELS")
        .map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect())
        .unwrap_or_else(|_| LEVELS_DB.to_vec());
    for &level in &levels {
        let gain_db_target = level; // scale speech to this RMS
        let mut raw = Acc::default();
        let mut pipe = Acc::default();
        let mut oracle = Acc::default();
        for (text, src) in &sources {
            let sr = rms(src);
            assert!(sr > 0.01, "say fixture unexpectedly quiet: rms={sr}");
            let scaled: Vec<f32> = src
                .iter()
                .map(|x| (*x as f64 / sr * 10f64.powf(gain_db_target / 20.)) as f32)
                .collect();
            // 0.4 s noise lead-in + speech over noise + 0.3 s noise tail.
            let mut clip: Vec<f32> = Vec::with_capacity(scaled.len() + 11200);
            clip.extend(&nz[..6400]);
            clip.extend(scaled.iter().zip(&nz[6400..]).map(|(a, b)| a + b));
            clip.extend(scaled.iter().map(|_| 0.));
            clip.truncate(6400 + scaled.len());
            clip.extend(&nz[6400..6400 + 4800]);
            let refv = words(text);
            if !pipeline_only {
                raw.add(&refv, &transcribe(&asr, &clip));
            }
            pipe.add(&refv, &transcribe(&asr, &pipeline(&clip)));
            if !pipeline_only {
                // Oracle: boost whole clip toward -21 dBFS speech RMS, cap +36 dB over the scaled level.
                let ob = (level.max(-21. - 36.)).min(level);
                let ogain = 10f64.powf(((-21.) - ob).clamp(0., 36.) / 20.);
                let og: Vec<f32> = clip.iter().map(|x| (*x as f64 * ogain) as f32).collect();
                oracle.add(&refv, &transcribe(&asr, &og));
            }
        }
        println!("{}", raw.line(&format!("raw       {level:.0}dB")));
        println!("{}", pipe.line(&format!("pipeline  {level:.0}dB")));
        println!("{}", oracle.line(&format!("oracle-21 {level:.0}dB")));
        for (t, r) in ["raw", "pipeline", "oracle-21"]
            .iter()
            .zip([&raw, &pipe, &oracle])
        {
            println!("  [{t} {level:.0}dB] {}", r.texts.join(" | "));
        }
        if level == -20. {
            assert_eq!(
                pipe.nonempty, pipe.n,
                "normal-level pipeline must decode (harness sanity)"
            );
        }
        if strict && level == -40. {
            assert!(
                pipe.nonempty as f64 / pipe.n as f64 >= 0.8,
                "pipeline -40dB nonempty rate below 80% gate"
            );
        }
        if strict && level == -50. {
            assert!(
                pipe.nonempty as f64 / pipe.n as f64 >= 0.6,
                "pipeline -50dB nonempty rate below 60% gate"
            );
        }
        table.push((format!("raw {level:.0}"), raw));
        table.push((format!("pipeline {level:.0}"), pipe));
        table.push((format!("oracle {level:.0}"), oracle));
    }
    // Noise-floor-only controls: must not hallucinate-opportunistically.
    for (label, path) in [("raw-noise-only", 0), ("pipeline-noise-only", 1)] {
        let clip = &nz[..16000 * 3];
        let piped;
        let use_clip: &[f32] = if path == 0 {
            clip
        } else {
            piped = pipeline(clip);
            &piped
        };
        let out = transcribe(&asr, use_clip);
        let w = words(&out).len();
        println!("CONTROL {label:>18} inserted_words={w} text={out:?}");
        if strict {
            assert!(
                w <= 2,
                "{label} hallucinated {w} words from noise floor only"
            );
        }
    }
    println!("=== summary ===");
    for (label, a) in &table {
        println!("{}", a.line(label));
    }
}
