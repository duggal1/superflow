//! Actual pinned production models; synthesized audio, not a microphone benchmark.
#[allow(
    dead_code,
    reason = "This harness uses a subset of the production module"
)]
#[path = "../src/audio.rs"]
mod audio;
#[path = "../src/audio_publication.rs"]
mod audio_publication;
#[allow(
    dead_code,
    reason = "This harness uses a subset of the production module"
)]
#[path = "../src/audio_spool.rs"]
mod audio_spool;
#[allow(
    dead_code,
    reason = "This harness uses a subset of the production module"
)]
#[path = "../src/inference.rs"]
mod inference;
#[path = "../src/models.rs"]
mod models;
#[path = "../src/normalization.rs"]
mod normalization;
#[allow(
    dead_code,
    reason = "This harness uses a subset of the production module"
)]
#[path = "../src/session_audio.rs"]
mod session_audio;
#[allow(
    dead_code,
    reason = "This harness uses a subset of the production module"
)]
#[path = "../src/storage.rs"]
mod storage;
use std::{fs, path::Path, process::Command, sync::atomic::AtomicBool, time::Instant};
fn checked(command: &mut Command) {
    assert!(
        command
            .status()
            .expect("fixture generator unavailable")
            .success(),
        "fixture generator failed: {command:?}"
    )
}
fn samples(path: &Path) -> Vec<f32> {
    let bytes = fs::read(path).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let mut offset = 12;
    let mut format_ok = false;
    let mut data = None;
    while offset + 8 <= bytes.len() {
        let name = &bytes[offset..offset + 4];
        let len = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;
        assert!(len <= bytes.len() - offset, "invalid WAV chunk length");
        let block = &bytes[offset..offset + len];
        if name == b"fmt " {
            assert!(len >= 16);
            assert_eq!(u16::from_le_bytes(block[..2].try_into().unwrap()), 1);
            assert_eq!(u16::from_le_bytes(block[2..4].try_into().unwrap()), 1);
            assert_eq!(u32::from_le_bytes(block[4..8].try_into().unwrap()), 16000);
            assert_eq!(u16::from_le_bytes(block[14..16].try_into().unwrap()), 16);
            format_ok = true;
        }
        if name == b"data" {
            data = Some(block)
        }
        offset += len + (len % 2);
    }
    assert!(format_ok);
    let data = data.expect("missing WAV payload");
    assert_eq!(data.len() % 2, 0);
    data.as_chunks::<2>()
        .0
        .iter()
        .map(|v| i16::from_le_bytes([v[0], v[1]]) as f32 / 32768.)
        .collect()
}
#[test]
fn production_models_execute() {
    let root = std::env::temp_dir().join(format!(
        "superflow-model-acceptance-{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&root).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            if let Err(e) = fs::remove_dir_all(&self.0) {
                eprintln!("Acceptance fixture cleanup: {e}")
            }
        }
    }
    let _cleanup = Cleanup(root.clone());
    let models = std::env::var_os("SUPERFLOW_TEST_MODELS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("models"));
    if std::env::var_os("SUPERFLOW_TEST_MODELS").is_some() {
        assert!(
            models::installed(&models),
            "Test cache must match production pins"
        );
    }
    models::install(&models, |_, _, _| {})
        .expect("pinned production model download and integrity check");
    let start = Instant::now();
    let engine = inference::Engine::load(&models.join(models::VERSION))
        .expect("initialize and prewarm actual production models");
    println!("model_warmup_ms={}", start.elapsed().as_millis());
    for (input, expected) in [
        ("um", ""),
        ("the answer is forty two no sorry forty three", "43"),
        (
            "send it to support at superwhisper dot com",
            "support@superwhisper.com",
        ),
        ("do not deploy this change", "deploy"),
    ] {
        let start = Instant::now();
        let outcome = engine
            .cleanup_outcome(input)
            .expect("OpenWhispr real inference");
        assert!(
            !outcome.is_degraded(),
            "OpenWhispr fixture case degraded: {}",
            outcome.reasons().join("; ")
        );
        let result = outcome.text().to_string();
        println!("editor_case_ms={}", start.elapsed().as_millis());
        if expected.is_empty() {
            assert!(result.is_empty(), "filler should produce no text")
        } else {
            assert!(
                result.to_lowercase().contains(expected),
                "expected semantic result {expected}, got {result}"
            );
            if expected == "43" {
                assert!(!result.contains("42"), "retracted number survived")
            }
        }
    }
    for (spoken, expected) in [
        (
            "Tasks: bullet point ship it. Bullet point run tests.",
            "Tasks:\n- Ship it.\n- Run tests.",
        ),
        (
            "Hi. New paragraph thanks. New line alex.",
            "Hi.\n\nThanks.\nAlex.",
        ),
    ] {
        let outcome = engine.cleanup_outcome(spoken).unwrap();
        assert!(!outcome.is_degraded());
        let text = normalization::basic(outcome.text(), &[]).unwrap();
        assert_eq!(normalization::format(&text), expected);
    }
    let aiff = root.join("fixture.aiff");
    let wav = root.join("fixture.wav");
    checked(
        Command::new("say")
            .arg("-o")
            .arg(&aiff)
            .arg("The blue notebook is on the desk."),
    );
    checked(
        Command::new("afconvert")
            .args(["-f", "WAVE", "-d", "LEI16@16000", "-c", "1"])
            .arg(&aiff)
            .arg(&wav),
    );
    let pcm = samples(&wav);
    assert!(pcm.len() > 16000);
    let dir = root.join("recording");
    fs::create_dir(&dir).unwrap();
    let mut spool = audio_spool::Spool::create(&dir).unwrap();
    for (i, chunk) in pcm.chunks(1280).enumerate() {
        spool
            .append(chunk, 16000., (i * 1280) as f64 / 16000., chunk)
            .unwrap()
    }
    spool.sync(&dir).unwrap();
    drop(spool);
    let start = Instant::now();
    let (raw, count) = engine
        .recognize(&dir, &AtomicBool::new(true), None, |_, _| {})
        .expect("real Nemotron replay");
    println!(
        "asr_replay_ms={} samples={count}",
        start.elapsed().as_millis()
    );
    assert_eq!(count, pcm.len() as u64);
    let raw = raw.to_lowercase();
    for word in ["blue", "desk"] {
        assert!(raw.contains(word), "ASR fixture missing {word}: {raw}")
    }
    let outcome = engine
        .cleanup_outcome(&raw)
        .expect("real OpenWhispr after ASR");
    assert!(
        !outcome.is_degraded(),
        "OpenWhispr replay degraded: {}",
        outcome.reasons().join("; ")
    );
    assert!(outcome.text().to_lowercase().contains("desk"));
}
