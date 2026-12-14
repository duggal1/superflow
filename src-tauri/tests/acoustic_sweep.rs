//! a02 reproducible acoustic sweep: speech LEVEL and SNR varied independently
//! (crossed grid), raw vs each production conditioning stage, real pinned
//! Nemotron + Silero from the canonical installed-model dir. DEGRADED: the
//! corpus is macOS `say` voiced speech scaled to exact RMS levels over
//! deterministic fan noise — that isolates level/SNR/conditioner effects but
//! is NOT genuine whisper. Human whisper needs the capture protocol in
//! `.proof/recovery/a02/whisper-capture-protocol.md` (NOT_VERIFIED until run).
//!
//! Heavy + ignored: needs real models + macOS `say`/`afconvert`.
//!   cargo test --release --manifest-path src-tauri/Cargo.toml \
//!     --test acoustic_sweep -- --ignored --nocapture
//! Env:
//!   SUPERFLOW_MODEL_DIR   model dir (default: canonical installed dir under $HOME)
//!   SUPERFLOW_SWEEP_SMOKE=1        levels{-20,-40} x snr{clean,20} x stages{raw,full,oracle}, 2 utts
//!   SUPERFLOW_SWEEP_LEVELS=-20,-30,-40,-50   (dBFS whole-clip speech RMS)
//!   SUPERFLOW_SWEEP_SNRS=clean,30,20,10      (clean = no added noise, silence lead)
//!   SUPERFLOW_SWEEP_STAGES=raw,hpf,leveler,full,oracle
//!   SUPERFLOW_SWEEP_OUT=<json path>          (default /tmp/superflow-acoustic-sweep.json)
//!   SUPERFLOW_SWEEP_VAD=0                    (skip Silero metadata)
//!
//! Stages (all at 48 kHz in, 16 kHz out to ASR):
//!   raw     resampler only (production ASR input shape, no conditioning)
//!   hpf     80 Hz Butterworth high-pass + resampler
//!   leveler production Conditioner (HPF + gain lane) + resampler, NO limiter
//!   full    production Pipeline (conditioner + resampler + lookahead limiter)
//!   oracle  diagnostic: whole-clip speech-RMS gain to -21 dBFS (cap +36 dB) + resampler
//! Wiring assert: leveler+limiter composition must equal Pipeline bit-for-bit.
//!
//! Per cell: micro WER, empty (false no-speech) rate, strict first/last word,
//! Devanagari script flips (language=auto is production; flips are recorded so
//! conditioner effects are never confused with language policy), input/output
//! clipping + peak, max conditioner gain, Silero any-speech rate on raw and on
//! full output (metadata only — Silero never gates PCM, see inference.rs).
//! Noise-only controls (fan noise at -55/-45/-35 dBFS) report hallucinated
//! words for raw and full.
#[allow(dead_code, reason = "This harness uses a subset of the production module")]
#[path = "../src/audio.rs"]
mod audio;
use sherpa_onnx::{
    OnlineRecognizer, OnlineRecognizerConfig, VadModelConfig, VoiceActivityDetector,
};
use std::path::{Path, PathBuf};
use std::process::Command;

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
        "Daniel",
        "She bravely packed the fragile glasses into the wooden crate.",
    ),
    (
        "Daniel",
        "The quick brown fox outran the lazy dog near the river bank.",
    ),
];
const DEFAULT_LEVELS: &[f64] = &[-20., -30., -40., -50.];
const DEFAULT_SNRS: &[Option<f64>] = &[None, Some(30.), Some(20.), Some(10.)];

fn model_dir() -> PathBuf {
    if let Ok(d) = std::env::var("SUPERFLOW_MODEL_DIR") {
        return PathBuf::from(d);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/Users/harshitduggal".into());
    PathBuf::from(home).join("Library/Application Support/com.duggal.superflow/models")
}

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
        let payload = &bytes[offset + 8..offset + 8 + len];
        if name == b"fmt " {
            assert_eq!(
                u32::from_le_bytes(payload[4..8].try_into().unwrap()),
                SRC_RATE as u32,
                "say fixture must be 48 kHz"
            );
        }
        if name == b"data" {
            data = Some(payload);
        }
        offset += 8 + len + (len % 2);
    }
    let data = data.expect("missing WAV payload");
    data.as_chunks::<2>().0.iter()
        .map(|v| i16::from_le_bytes([v[0], v[1]]) as f32 / 32768.)
        .collect()
}
fn rms(x: &[f32]) -> f64 {
    if x.is_empty() {
        0.
    } else {
        (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }
}
fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0f32, |m, v| m.max(v.abs()))
}
fn clip_frac(x: &[f32]) -> f64 {
    if x.is_empty() {
        0.
    } else {
        x.iter().filter(|v| v.abs() >= 0.99).count() as f64 / x.len() as f64
    }
}

// Deterministic fan-like noise (same generator family as acoustics_ablation).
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
            lp += 0.08 * (w - lp);
            let t = i as f32 / SRC_RATE as f32;
            lp * 1.4
                + 0.25 * (2. * std::f32::consts::PI * 100. * t).sin()
                + 0.12 * (2. * std::f32::consts::PI * 200. * t).sin()
        })
        .collect()
}
fn scaled_to_rms(src: &[f32], target_dbfs: f64) -> Vec<f32> {
    let r = rms(src);
    assert!(r > 1e-6, "source unexpectedly silent");
    let g = 10f64.powf(target_dbfs / 20.) / r;
    src.iter().map(|x| (*x as f64 * g) as f32).collect()
}

/// Build one clip at 48 kHz: 0.4 s lead + speech at `level_dbfs` whole-clip RMS
/// over continuous noise at the SNR-implied level + 0.3 s tail. `snr=None` is
/// clean (no added noise; lead/tail are silence). SNR is defined over the
/// speech region's whole-clip RMS vs added-noise RMS.
fn build_clip(speech48: &[f32], level_dbfs: f64, snr: Option<f64>, seed: u64) -> Vec<f32> {
    let speech = scaled_to_rms(speech48, level_dbfs);
    let lead = SRC_RATE * 2 / 5; // 0.4 s
    let tail = SRC_RATE * 3 / 10; // 0.3 s
    match snr {
        None => {
            let mut v = vec![0f32; lead];
            v.extend_from_slice(&speech);
            v.extend(vec![0f32; tail]);
            v
        }
        Some(db) => {
            let noise_dbfs = level_dbfs - db;
            let noise = scaled_to_rms(&fan_noise(lead + speech.len() + tail, seed), noise_dbfs);
            let mut v = noise[..lead].to_vec();
            v.extend(speech.iter().zip(&noise[lead..]).map(|(a, b)| a + b));
            v.extend(&noise[lead + speech.len()..]);
            v
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Raw,
    Hpf,
    Leveler,
    Full,
    Oracle,
}
impl Stage {
    fn name(self) -> &'static str {
        match self {
            Stage::Raw => "raw",
            Stage::Hpf => "hpf",
            Stage::Leveler => "leveler",
            Stage::Full => "full",
            Stage::Oracle => "oracle",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "raw" => Stage::Raw,
            "hpf" => Stage::Hpf,
            "leveler" => Stage::Leveler,
            "full" => Stage::Full,
            "oracle" => Stage::Oracle,
            _ => return None,
        })
    }
}
struct StageOut {
    pcm16: Vec<f32>,
    max_gain: f32,
}
fn run_stage(stage: Stage, input: &[f32], oracle_gain_db: f64) -> StageOut {
    let mut out: Vec<f32> = Vec::with_capacity(input.len() / 3);
    let mut max_gain = 1f32;
    match stage {
        Stage::Raw => {
            let mut r = audio::Resampler::new(SRC_RATE as f64);
            for chunk in input.chunks(1024) {
                r.append(chunk, &mut out);
            }
        }
        Stage::Oracle => {
            let g = 10f64.powf(oracle_gain_db.clamp(0., 36.) / 20.) as f32;
            let mut r = audio::Resampler::new(SRC_RATE as f64);
            for chunk in input.chunks(1024) {
                let v: Vec<f32> = chunk.iter().map(|x| x * g).collect();
                r.append(&v, &mut out);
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
        Stage::Leveler => {
            let mut c = audio::Conditioner::default();
            let mut r = audio::Resampler::new(SRC_RATE as f64);
            for chunk in input.chunks(1024) {
                let mut v = chunk.to_vec();
                let rd = c.process(&mut v, SRC_RATE as f64);
                max_gain = max_gain.max(rd.gain);
                r.append(&v, &mut out);
            }
        }
        Stage::Full => {
            let mut p = audio::Pipeline::new(SRC_RATE as f64);
            for chunk in input.chunks(1024) {
                let mut v = chunk.to_vec();
                let mut o: Vec<f32> = Vec::new();
                let rd = p.process(&mut v, SRC_RATE as f64, &mut o);
                max_gain = max_gain.max(rd.gain);
                out.extend(o);
            }
        }
    }
    StageOut {
        pcm16: out,
        max_gain,
    }
}
/// leveler+limiter composition (must equal Pipeline; wiring proof only).
fn run_leveler_limiter(input: &[f32]) -> Vec<f32> {
    let mut out: Vec<f32> = Vec::with_capacity(input.len() / 3);
    let mut c = audio::Conditioner::default();
    let mut r = audio::Resampler::new(SRC_RATE as f64);
    let mut lim = audio::Limiter::new();
    for chunk in input.chunks(1024) {
        let mut v = chunk.to_vec();
        c.process(&mut v, SRC_RATE as f64);
        let mut tmp: Vec<f32> = Vec::new();
        r.append(&v, &mut tmp);
        lim.process(&mut tmp);
        out.extend(tmp);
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
fn is_flip(hyp: &str) -> bool {
    hyp.chars().any(|c| ('\u{0900}'..='\u{097F}').contains(&c))
}

#[derive(Default)]
struct Agg {
    errs: usize,
    ref_words: usize,
    first_hit: usize,
    last_hit: usize,
    empty: usize,
    flips: usize,
    n: usize,
    vad_raw_any: usize,
    vad_full_any: usize,
    gains: Vec<f32>,
    peak_out_max: f32,
}
impl Agg {
    fn line(&self, label: &str, extra: &str) -> String {
        let n = self.n.max(1) as f64;
        let wer = self.errs as f64 / self.ref_words.max(1) as f64;
        format!(
            "{label:<44} n={} wer={:.4} first={:.2} last={:.2} empty={} flips={} vad_raw={:.2} vad_full={:.2} gain_max={:.1} gain_med={:.1} {extra}",
            self.n,
            wer,
            self.first_hit as f64 / n,
            self.last_hit as f64 / n,
            self.empty,
            self.flips,
            self.vad_raw_any as f64 / n,
            self.vad_full_any as f64 / n,
            self.gains.iter().copied().fold(0f32, f32::max),
            median(&self.gains),
        )
    }
}
fn median(v: &[f32]) -> f32 {
    if v.is_empty() {
        return 0.;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    s[s.len() / 2]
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
    let asr = OnlineRecognizer::create(&cfg).expect("Nemotron initialization failed");
    let warm = asr.create_stream();
    warm.accept_waveform(16000, &[0.0; 16000]);
    warm.input_finished();
    while asr.is_ready(&warm) {
        asr.decode(&warm)
    }
    asr
}
fn recognize(asr: &OnlineRecognizer, samples: &[f32]) -> String {
    let stream = asr.create_stream();
    stream.set_option("language", "auto"); // production shape (a03 owns language policy)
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
fn vad_any(vad: &VoiceActivityDetector, samples16: &[f32]) -> bool {
    vad.reset();
    let mut ever = false;
    for chunk in samples16.chunks(512) {
        vad.accept_waveform(chunk);
        ever |= vad.detected();
        while !vad.is_empty() {
            vad.pop();
            ever = true;
        }
    }
    vad.flush();
    ever |= vad.detected();
    while !vad.is_empty() {
        vad.pop();
        ever = true;
    }
    ever
}
fn make_vad(model: &Path) -> VoiceActivityDetector {
    // Exact production config (inference.rs Engine::load).
    let mut v = VadModelConfig {
        sample_rate: 16000,
        num_threads: 1,
        provider: Some("cpu".into()),
        ..Default::default()
    };
    v.silero_vad.model = Some(model.join("silero.onnx").to_string_lossy().into_owned());
    v.silero_vad.threshold = 0.30;
    v.silero_vad.min_silence_duration = 0.8;
    v.silero_vad.min_speech_duration = 0.1;
    v.silero_vad.window_size = 512;
    v.silero_vad.max_speech_duration = 30.;
    VoiceActivityDetector::create(&v, 40.).expect("Silero initialization failed")
}

#[test]
#[ignore = "heavy: real Nemotron+Silero + macOS say; run explicitly with --ignored (see header)"]
fn acoustic_sweep() {
    let model = model_dir();
    for (f, min) in [
        ("encoder.int8.onnx", 100_000_000u64),
        ("decoder.int8.onnx", 1_000_000),
        ("joiner.int8.onnx", 1_000_000),
        ("tokens.txt", 10_000),
        ("silero.onnx", 1_000_000),
    ] {
        let m = std::fs::metadata(model.join(f))
            .unwrap_or_else(|_| panic!("BLOCKED-MODEL-MISSING: {} under {}", f, model.display()))
            .len();
        assert!(m >= min, "BLOCKED-MODEL-MISSING: {f} is {m} bytes");
        println!("MODEL {f} bytes={m}");
    }
    let smoke = std::env::var("SUPERFLOW_SWEEP_SMOKE").is_ok();
    let do_vad = std::env::var("SUPERFLOW_SWEEP_VAD").map(|v| v != "0").unwrap_or(true);
    let levels: Vec<f64> = if smoke {
        vec![-20., -40.]
    } else if let Ok(v) = std::env::var("SUPERFLOW_SWEEP_LEVELS") {
        v.split(',').filter_map(|x| x.trim().parse().ok()).collect()
    } else {
        DEFAULT_LEVELS.to_vec()
    };
    let snrs: Vec<Option<f64>> = if smoke {
        vec![None, Some(20.)]
    } else if let Ok(v) = std::env::var("SUPERFLOW_SWEEP_SNRS") {
        v.split(',')
            .map(|x| {
                let x = x.trim();
                if x == "clean" || x.is_empty() {
                    None
                } else {
                    x.parse::<f64>().ok()
                }
            })
            .collect()
    } else {
        DEFAULT_SNRS.to_vec()
    };
    let stages: Vec<Stage> = if smoke {
        vec![Stage::Raw, Stage::Full, Stage::Oracle]
    } else if let Ok(v) = std::env::var("SUPERFLOW_SWEEP_STAGES") {
        v.split(',').filter_map(|x| Stage::parse(x.trim())).collect()
    } else {
        vec![Stage::Raw, Stage::Hpf, Stage::Leveler, Stage::Full, Stage::Oracle]
    };
    let sentences: Vec<(&str, &str)> = if smoke {
        SENTENCES[..2].to_vec()
    } else {
        SENTENCES.to_vec()
    };

    let root = std::env::temp_dir().join(format!("superflow-sweep2-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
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
    // Wiring proof: Pipeline == conditioner+resampler+limiter composition.
    let probe = build_clip(&corpus[0].1, -40., Some(20.), 4242);
    assert_eq!(
        run_stage(Stage::Full, &probe, 0.).pcm16,
        run_leveler_limiter(&probe),
        "Pipeline != leveler+limiter composition (harness wiring broken)"
    );
    println!("WIRING full==leveler+limiter OK");

    let asr = recognizer(&model);
    let vad = if do_vad { Some(make_vad(&model)) } else { None };
    let t0 = std::time::Instant::now();
    let mut rows = Vec::new();
    let mut detail = Vec::new();
    let mut runs = 0usize;
    for &level in &levels {
        for &snr in &snrs {
            // Raw-resampled PCM + VAD are stage-independent; compute once per utt.
            let mut per_utt: Vec<(Vec<f32>, bool, Vec<f32>)> = Vec::new(); // clip48, vad_raw, full_pcm (lazy)
            for (ui, (_text, clean)) in corpus.iter().enumerate() {
                let clip = build_clip(clean, level, snr, 7919 * (ui as u64 + 1) + 13);
                let raw_pcm = run_stage(Stage::Raw, &clip, 0.).pcm16;
                let vraw = vad.as_ref().map(|v| vad_any(v, &raw_pcm)).unwrap_or(false);
                per_utt.push((clip, vraw, Vec::new()));
            }
            for &stage in &stages {
                let mut agg = Agg::default();
                for (ui, (text, _clean)) in corpus.iter().enumerate() {
                    let (clip, vraw, _) = &per_utt[ui];
                    let oracle_db = (-21. - level).clamp(0., 36.);
                    let out = run_stage(stage, clip, oracle_db);
                    let hyp = recognize(&asr, &out.pcm16);
                    runs += 1;
                    let (r, h) = (words(text), words(&hyp));
                    agg.errs += edit(&r, &h);
                    agg.ref_words += r.len();
                    agg.n += 1;
                    if h.is_empty() {
                        agg.empty += 1;
                    } else {
                        if h[0] == r[0] {
                            agg.first_hit += 1;
                        }
                        if h.last() == r.last() {
                            agg.last_hit += 1;
                        }
                    }
                    if is_flip(&hyp) {
                        agg.flips += 1;
                    }
                    if *vraw {
                        agg.vad_raw_any += 1;
                    }
                    let vfull = vad
                        .as_ref()
                        .map(|v| vad_any(v, &out.pcm16))
                        .unwrap_or(false);
                    if vfull {
                        agg.vad_full_any += 1;
                    }
                    agg.gains.push(out.max_gain);
                    agg.peak_out_max = agg.peak_out_max.max(peak(&out.pcm16));
                    detail.push(serde_json::json!({
                        "level_dbfs": level, "snr_db": snr, "stage": stage.name(), "utt": ui,
                        "ref": text, "hyp": hyp, "peak_in": peak(clip), "clipfrac_in": clip_frac(clip),
                        "peak_out": peak(&out.pcm16), "clipfrac_out": clip_frac(&out.pcm16),
                        "gain_max": out.max_gain, "vad_raw": vraw, "vad_full": vfull,
                    }));
                }
                let snr_label = snr.map(|s| format!("snr{s:.0}")).unwrap_or_else(|| "clean".into());
                let extra = format!("peak_out_max={:.3}", agg.peak_out_max);
                println!(
                    "{}",
                    agg.line(
                        &format!("lvl{level:.0} {snr_label} {}", stage.name()),
                        &extra
                    )
                );
                rows.push(serde_json::json!({
                    "level_dbfs": level, "snr_db": snr, "stage": stage.name(), "n": agg.n,
                    "ref_words": agg.ref_words, "errs": agg.errs,
                    "wer": agg.errs as f64 / agg.ref_words.max(1) as f64,
                    "first": agg.first_hit, "last": agg.last_hit, "empty": agg.empty, "flips": agg.flips,
                    "vad_raw_any": agg.vad_raw_any, "vad_full_any": agg.vad_full_any,
                    "gain_max": agg.gains.iter().copied().fold(0f32, f32::max),
                    "gain_median": median(&agg.gains), "peak_out_max": agg.peak_out_max,
                }));
            }
        }
    }
    // Noise-only hallucination controls.
    let mut controls = Vec::new();
    for &ndb in &[-55f64, -45., -35.] {
        let clip = scaled_to_rms(&fan_noise(SRC_RATE * 3, 999), ndb);
        for stage in [Stage::Raw, Stage::Full] {
            let out = run_stage(stage, &clip, 0.);
            let hyp = recognize(&asr, &out.pcm16);
            runs += 1;
            let vfas = vad
                .as_ref()
                .map(|v| vad_any(v, &out.pcm16))
                .unwrap_or(false);
            let w = words(&hyp).len();
            println!(
                "CONTROL noise{ndb:.0} {} words={w} vad_any={vfas} gain_max={:.1} hyp={hyp:?}",
                stage.name(),
                out.max_gain
            );
            controls.push(serde_json::json!({"noise_dbfs": ndb, "stage": stage.name(), "words": w, "hyp": hyp, "vad_any": vfas, "gain_max": out.max_gain}));
        }
    }
    println!(
        "SWEEP elapsed_ms={} runs={} (DEGRADED scaled say speech; not whisper)",
        t0.elapsed().as_millis(),
        runs
    );
    let out = std::env::var("SUPERFLOW_SWEEP_OUT")
        .unwrap_or_else(|_| "/tmp/superflow-acoustic-sweep.json".into());
    std::fs::write(
        &out,
        serde_json::json!({"rows": rows, "detail": detail, "controls": controls,
            "levels": levels, "snrs": snrs}).to_string(),
    )
    .unwrap();
    println!("SWEEP_JSON {out}");
    let _ = std::fs::remove_dir_all(&root);
}
