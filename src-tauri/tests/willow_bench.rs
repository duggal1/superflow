//! Willow-corpus benchmark on the PRODUCTION engine path (replayed real audio).
//!
//! Production code under test (path-included, not reimplemented):
//! `audio::Pipeline` (conditioner + resampler + limiter, 1024-sample capture
//! blocks), `audio_spool::Spool` journal + checkpoint, `inference::Engine`
//! (Nemotron streaming + Silero VAD metadata + OpenWhispr worker), and the
//! session.rs finalize semantics re-stated below (cleanup -> filler/no_speech
//! rule -> `normalization::basic` + `format`). Only the session.rs glue is
//! restated here because session.rs needs the Tauri runtime.
//!
//! DEGRADED by design: decoded Willow opus (24 kHz) at 16 kHz, no live mic,
//! no pre-roll ring (the recording already starts at Willow's trigger).
//!
//! Env:
//!   BENCH_MANIFEST  TSV `qid<TAB>wav_path` (16 kHz mono s16 WAV)
//!   BENCH_OUT       JSONL output (one row per clip x arm)
//!   BENCH_ARMS      comma list `cond:lang`, cond in raw|pipe|hpf, lang = Nemotron
//!                   prompt language (auto|en|...). Default `pipe:en` (= shipping).
//!   BENCH_CLEANUP   1 = run OpenWhispr cleanup + normalization on every arm
//!   BENCH_RAW_IN    JSONL of earlier rows: skip ASR, re-run cleanup on their `raw`
//!   BENCH_LIVE      1 = real-time publication (streaming + release-to-text latency)
//!   BENCH_SPEED     live-mode speed factor (default 1.0 = real time)
//!   SUPERFLOW_MODEL_DIR  default: the canonical app models dir
//! Run: CARGO_BUILD_JOBS=1 nice -n 10 cargo test --manifest-path src-tauri/Cargo.toml \
//!      --release --test willow_bench -- --ignored --nocapture
#[allow(dead_code, reason = "This harness uses a subset of the production module")]
#[path = "../src/audio.rs"]
mod audio;
#[path = "../src/audio_publication.rs"]
mod audio_publication;
#[allow(dead_code, reason = "This harness uses a subset of the production module")]
#[path = "../src/audio_spool.rs"]
mod audio_spool;
#[allow(dead_code, reason = "This harness uses a subset of the production module")]
#[path = "../src/inference.rs"]
mod inference;
#[allow(dead_code)]
#[path="../src/models.rs"]
mod models;
#[path = "../src/normalization.rs"]
mod normalization;
#[allow(dead_code, reason = "This harness uses a subset of the production module")]
#[path = "../src/session_audio.rs"]
mod session_audio;
#[allow(dead_code, reason = "This harness uses a subset of the production module")]
#[path = "../src/storage.rs"]
mod storage;

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const BLOCK: usize = 1024; // capture.rs BLOCK
const SYNC_EVERY: f64 = 0.150; // capture.rs CHECKPOINT_INTERVAL

fn model_dir() -> PathBuf {
    std::env::var("SUPERFLOW_MODEL_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap())
                .join("Library/Application Support/com.duggal.superflow/models/nemotron-en-v1")
        })
}

fn read_wav16(path: &Path) -> Vec<f32> {
    let b = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert!(&b[..4] == b"RIFF" && &b[8..12] == b"WAVE", "not a WAV");
    let mut off = 12;
    let mut data: &[u8] = &[];
    while off + 8 <= b.len() {
        let id = &b[off..off + 4];
        let len = u32::from_le_bytes(b[off + 4..off + 8].try_into().unwrap()) as usize;
        let body = &b[off + 8..(off + 8 + len).min(b.len())];
        if id == b"fmt " {
            assert_eq!(u16::from_le_bytes([body[2], body[3]]), 1, "mono");
            assert_eq!(u32::from_le_bytes(body[4..8].try_into().unwrap()), 16000);
            assert_eq!(u16::from_le_bytes([body[14], body[15]]), 16);
        }
        if id == b"data" {
            data = body;
        }
        off += 8 + len + (len % 2);
    }
    data.as_chunks::<2>().0.iter()
        .map(|v| i16::from_le_bytes([v[0], v[1]]) as f32 / 32768.)
        .collect()
}

/// Condition exactly as capture does (Pipeline per 1024-sample block), or a
/// stage-isolation variant. Returns (conditioned, clip stats json).
fn condition(x: &[f32], cond: &str) -> (Vec<f32>, serde_json::Value) {
    match cond {
        "raw" => (x.to_vec(), serde_json::Value::Null),
        "hpf" => {
            let mut y = x.to_vec();
            audio::HighPass::new(16000., audio::HPF_HZ).process(&mut y);
            (y, serde_json::Value::Null)
        }
        "pipe" => {
            let mut p = audio::Pipeline::new(16000.);
            let mut out = Vec::with_capacity(x.len());
            let mut gains = Vec::new();
            for b in x.chunks(BLOCK) {
                let mut b = b.to_vec();
                let r = p.process(&mut b, 16000., &mut out);
                gains.push(r.gain);
            }
            let s = p.clip_stats();
            let mut g = gains.clone();
            g.sort_by(|a, b| a.total_cmp(b));
            let q = |p: f64| g[((g.len() - 1) as f64 * p) as usize];
            (
                out,
                serde_json::json!({"in_clipped": s.input_clipped, "out_peak": s.output_peak,
                    "limited": s.limited_samples, "gain_p10": q(0.1), "gain_p50": q(0.5),
                    "gain_p90": q(0.9), "gain_max": q(1.0)}),
            )
        }
        other => panic!("unknown cond {other}"),
    }
}

fn session_dir(root: &Path, tag: &str) -> PathBuf {
    let d = root.join(format!("{tag}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&d).unwrap();
    d
}

fn journal(dir: &Path, conditioned: &[f32]) {
    let mut spool = audio_spool::Spool::create(dir).unwrap();
    for (i, c) in conditioned.chunks(1280).enumerate() {
        spool
            .append(c, 16000., (i * 1280) as f64 / 16000., c)
            .unwrap()
    }
    spool.sync(dir).unwrap();
}

struct Asr {
    raw: String,
    asr_ms: f64,
    release_to_raw_ms: Option<f64>,
    partials: usize,
    partials_before_release: usize,
    first_partial_ms: Option<f64>,
    vad_speech: bool,
}

fn recognize(engine: &inference::Engine, lang: &str, dir: &Path, conditioned: &[f32], live: Option<f64>) -> Result<Asr, String> {
    let mut partials = 0usize;
    let mut first: Option<f64> = None;
    let mut vad_speech = false;
    let started = Instant::now();
    match live {
        None => {
            journal(dir, conditioned);
            let (raw, _) = engine.recognize_in(lang, dir, &AtomicBool::new(true), None, |p, s| {
                if !p.trim().is_empty() {
                    partials += 1;
                    first.get_or_insert(started.elapsed().as_secs_f64() * 1000.);
                }
                vad_speech |= s;
            })?;
            Ok(Asr { raw, asr_ms: started.elapsed().as_secs_f64() * 1000., release_to_raw_ms: None,
                partials, partials_before_release: partials, first_partial_ms: first, vad_speech })
        }
        Some(speed) => {
            // Real-time writer thread: append 1024-sample blocks at wall-clock pace,
            // sync + publish every 150 ms like capture.rs, then raise `done`.
            let (writer, reader) = audio_publication::channel();
            let done = Arc::new(AtomicBool::new(false));
            let released_at: Arc<std::sync::Mutex<Option<Instant>>> = Default::default();
            let mut spool = audio_spool::Spool::create(dir).unwrap();
            let data = conditioned.to_vec();
            let (d2, dir2, rel2) = (done.clone(), dir.to_path_buf(), released_at.clone());
            let t0 = Instant::now();
            let w = std::thread::spawn(move || {
                let mut last_sync = 0.0f64;
                for (i, b) in data.chunks(BLOCK).enumerate() {
                    let due = (i * BLOCK + b.len()) as f64 / 16000. / speed;
                    let now = t0.elapsed().as_secs_f64();
                    if due > now {
                        std::thread::sleep(Duration::from_secs_f64(due - now));
                    }
                    spool.append(b, 16000., (i * BLOCK) as f64 / 16000., b).unwrap();
                    if due - last_sync >= SYNC_EVERY / speed {
                        writer.publish(spool.sync(&dir2).unwrap());
                        last_sync = due;
                    }
                }
                writer.publish(spool.sync(&dir2).unwrap());
                *rel2.lock().unwrap() = Some(Instant::now());
                d2.store(true, Ordering::Release);
                writer.notify();
            });
            let mut before = 0usize;
            let res = engine.recognize_in(lang, dir, &done, Some(&reader), |p, s| {
                if !p.trim().is_empty() {
                    partials += 1;
                    if !done.load(Ordering::Acquire) {
                        before += 1;
                    }
                    first.get_or_insert(started.elapsed().as_secs_f64() * 1000.);
                }
                vad_speech |= s;
            });
            let end = Instant::now();
            w.join().unwrap();
            let (raw, _) = res?;
            let rel = released_at.lock().unwrap().unwrap();
            Ok(Asr { raw, asr_ms: started.elapsed().as_secs_f64() * 1000.,
                release_to_raw_ms: Some(end.saturating_duration_since(rel).as_secs_f64() * 1000.),
                partials, partials_before_release: before, first_partial_ms: first, vad_speech })
        }
    }
}

/// session.rs finalize semantics after `store.raw()`.
fn finalize(engine: &inference::Engine, raw: &str) -> (String, String, String, String, f64) {
    let t = Instant::now();
    if raw.trim().is_empty() {
        return ("no_speech".into(), String::new(), String::new(), String::new(), 0.);
    }
    let outcome = match engine.cleanup_outcome(raw) {
        Ok(o) => o,
        Err(e) => return ("cleanup_error".into(), e, String::new(), String::new(), t.elapsed().as_secs_f64() * 1000.),
    };
    let clean = outcome.text().to_owned();
    let degraded_error = if outcome.is_degraded() {
        format!(
            "degraded: {} of {} groups unverified ({})",
            outcome.degraded_groups(),
            outcome.total_groups(),
            outcome.reasons().join("; ")
        )
    } else {
        String::new()
    };
    let ms = t.elapsed().as_secs_f64() * 1000.;
    if clean.trim().is_empty() {
        if !normalization::filler_only(raw) {
            return ("empty_substantive".into(), "OpenWhispr returned empty text for substantive speech".into(), clean, String::new(), ms);
        }
        return ("no_speech".into(), String::new(), clean, String::new(), ms);
    }
    match normalization::basic(&clean, &[]) {
        Ok(b) => (
            if degraded_error.is_empty() { "ok".into() } else { "degraded".into() },
            degraded_error,
            clean,
            normalization::format(&b),
            ms,
        ),
        Err(e) => ("normalize_error".into(), e, clean, String::new(), ms),
    }
}

fn max_rss_mb() -> f64 {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    u.ru_maxrss as f64 / 1024. / 1024. // macOS reports bytes
}

#[test]
#[ignore = "needs models + private corpus; run explicitly"]
fn willow_bench() {
    let manifest = std::env::var("BENCH_MANIFEST").expect("BENCH_MANIFEST");
    let out_path = std::env::var("BENCH_OUT").expect("BENCH_OUT");
    let arms_s = std::env::var("BENCH_ARMS").unwrap_or_else(|_| "pipe:en".into());
    let arms: Vec<(String, String)> = arms_s
        .split(',')
        .map(|a| {
            let (c, l) = a.split_once(':').unwrap_or((a, "auto"));
            (c.to_string(), l.to_string())
        })
        .collect();
    let do_cleanup = std::env::var("BENCH_CLEANUP").is_ok_and(|v| v == "1");
    let live = std::env::var("BENCH_LIVE")
        .is_ok_and(|v| v == "1")
        .then(|| std::env::var("BENCH_SPEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0));
    let raw_in: Option<std::collections::HashMap<(String, String), String>> =
        std::env::var("BENCH_RAW_IN").ok().map(|p| {
            fs::read_to_string(p)
                .unwrap()
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| {
                    let v: serde_json::Value = serde_json::from_str(l).unwrap();
                    ((v["qid"].as_str().unwrap().to_string(), v["arm"].as_str().unwrap().to_string()),
                        v["raw"].as_str().unwrap_or("").to_string())
                })
                .collect()
        });
    let scratch = std::env::temp_dir().join(format!("superflow-willow-bench-{}", std::process::id()));
    fs::create_dir_all(&scratch).unwrap();
    let t = Instant::now();
    let engine = inference::Engine::load(&model_dir()).expect("production Engine::load");
    eprintln!("engine_load_ms={:.0} rss_mb={:.0}", t.elapsed().as_secs_f64() * 1000., max_rss_mb());
    let mut out = fs::OpenOptions::new().create(true).append(true).open(&out_path).unwrap();
    let rows: Vec<(String, PathBuf)> = fs::read_to_string(&manifest)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let (q, p) = l.split_once('\t').unwrap();
            (q.to_string(), PathBuf::from(p))
        })
        .collect();
    for (i, (qid, wav)) in rows.iter().enumerate() {
        let x = read_wav16(wav);
        for (cond, lang) in &arms {
            let arm = format!("{cond}:{lang}");
            let mut row = serde_json::json!({"qid": qid, "arm": arm, "secs": x.len() as f64 / 16000.});
            let raw = if let Some(m) = &raw_in {
                match m.get(&(qid.clone(), arm.clone())) {
                    Some(r) => r.clone(),
                    None => continue,
                }
            } else {
                let (y, stats) = condition(&x, cond);
                let dir = session_dir(&scratch, qid);
                let r = recognize(&engine, lang, &dir, &y, live);
                let _ = fs::remove_dir_all(&dir);
                row["cond_stats"] = stats;
                match r {
                    Ok(a) => {
                        row["asr_ms"] = a.asr_ms.into();
                        row["release_to_raw_ms"] = serde_json::json!(a.release_to_raw_ms);
                        row["partials"] = a.partials.into();
                        row["partials_before_release"] = a.partials_before_release.into();
                        row["first_partial_ms"] = serde_json::json!(a.first_partial_ms);
                        row["vad_speech"] = a.vad_speech.into();
                        a.raw
                    }
                    Err(e) => {
                        row["status"] = "asr_error".into();
                        row["error"] = e.into();
                        writeln!(out, "{row}").unwrap();
                        continue;
                    }
                }
            };
            row["raw"] = raw.clone().into();
            if do_cleanup {
                let fb0 = inference::EDIT_FALLBACK_GROUPS.load(Ordering::Relaxed);
                let (status, error, clean, fin, ms) = finalize(&engine, &raw);
                row["fallback_groups"] =
                    (inference::EDIT_FALLBACK_GROUPS.load(Ordering::Relaxed) - fb0).into();
                row["status"] = status.into();
                row["error"] = error.into();
                row["clean"] = clean.into();
                row["final"] = fin.into();
                row["cleanup_ms"] = ms.into();
            }
            row["rss_mb"] = max_rss_mb().into();
            writeln!(out, "{row}").unwrap();
        }
        if (i + 1) % 10 == 0 {
            eprintln!("progress {}/{} elapsed_s={:.0}", i + 1, rows.len(), t.elapsed().as_secs_f64());
        }
    }
    let _ = fs::remove_dir_all(&scratch);
}
