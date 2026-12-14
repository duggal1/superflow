use crate::storage::{R, atomic, err};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    time::Duration,
};
const ASR: &str = "sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-80ms-int8-2026-06-11";
const ASR_SHA: &str = "fb170128c496db33a1fb9f5f9f823257f42f911224ee218bb429f3c2eaf90a8d";
const S1_SHA: &str = "3b41ebe2502cbd03e811d5d16b022f5ab551eda58d62597d152f89535003c634";
const VAD_SHA: &str = "a35ebf52fd3ce5f1469b2a36158dba761bc47b973ea3382b3186ca15b1f5af28";
const REQUIRED: [&str; 4] = [
    "encoder.int8.onnx",
    "decoder.int8.onnx",
    "joiner.int8.onnx",
    "tokens.txt",
];
const TOTAL: u64 = 475274007 + 484219808 + 1807522;
fn digest(p: &Path) -> R<String> {
    let mut f = File::open(p).map_err(err)?;
    let mut h = Sha256::new();
    let mut b = [0u8; 65536];
    loop {
        let n = f.read(&mut b).map_err(err)?;
        if n == 0 {
            break;
        }
        h.update(&b[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}
fn fetch_once(
    client: &reqwest::blocking::Client,
    path: &Path,
    url: &str,
    size: u64,
    sha: &str,
    mut progress: impl FnMut(u64),
) -> R<()> {
    if path.metadata().is_ok_and(|m| m.len() == size) && digest(path).is_ok_and(|h| h == sha) {
        progress(size);
        return Ok(());
    }
    let tmp = path.with_extension("part");
    let mut response = client
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(err)?;
    let mut file = File::create(&tmp).map_err(err)?;
    let mut b = [0u8; 65536];
    let mut written = 0;
    let mut h = Sha256::new();
    loop {
        let n = response.read(&mut b).map_err(err)?;
        if n == 0 {
            break;
        }
        written += n as u64;
        if written > size {
            return Err("Model transfer exceeds pinned length".into());
        }
        file.write_all(&b[..n]).map_err(err)?;
        h.update(&b[..n]);
        progress(written);
    }
    if written != size || format!("{:x}", h.finalize()) != sha {
        return Err("Model transfer failed integrity verification".into());
    }
    file.sync_all().map_err(err)?;
    drop(file);
    fs::rename(tmp, path).map_err(err)?;
    Ok(())
}
fn fetch(
    client: &reqwest::blocking::Client,
    path: &Path,
    url: &str,
    size: u64,
    sha: &str,
    mut progress: impl FnMut(u64),
) -> R<()> {
    const ATTEMPTS: usize = 3;
    let mut last = String::new();
    for attempt in 0..ATTEMPTS {
        match fetch_once(client, path, url, size, sha, &mut progress) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = e;
                if last.contains("integrity verification") || last.contains("pinned length") {
                    break;
                }
                if attempt + 1 < ATTEMPTS {
                    std::thread::sleep(Duration::from_millis(500 * (1u64 << attempt)));
                }
            }
        }
    }
    Err(last)
}
/// Every file the engine loads, in load order.
const INSTALLED: [&str; 6] = [
    "encoder.int8.onnx",
    "decoder.int8.onnx",
    "joiner.int8.onnx",
    "tokens.txt",
    "s1.gguf",
    "silero.onnx",
];
const STAMP: &str = "verified.json";

/// Pinned digests for the files that are not covered by `asr-manifest.json`.
struct Pins {
    s1: &'static str,
    vad: &'static str,
}
const PINS: Pins = Pins {
    s1: S1_SHA,
    vad: VAD_SHA,
};

/// Cheap identity of a file: length, mtime (ns) and inode. Any rewrite,
/// replacement or truncation changes it.
fn fingerprint(p: &Path) -> Option<(u64, i128, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::metadata(p).ok()?;
    let mtime = m.mtime() as i128 * 1_000_000_000 + m.mtime_nsec() as i128;
    Some((m.len(), mtime, m.ino()))
}
fn fingerprints(root: &Path) -> Option<Vec<(u64, i128, u64)>> {
    INSTALLED
        .iter()
        .chain(std::iter::once(&"asr-manifest.json"))
        .map(|n| fingerprint(&root.join(n)))
        .collect()
}
/// Record the current fingerprints as verified. The caller must have just
/// verified every file's pinned digest itself (install() does: downloads
/// hash while streaming against the pins, extraction digests each member
/// of the already-verified archive).
fn stamp_current(root: &Path) -> R<()> {
    let current = fingerprints(root).ok_or("Installed models are incomplete")?;
    let bytes = serde_json::to_vec(&current).map_err(err)?;
    atomic(&root.join(STAMP), &bytes)
}
/// Full SHA-256 verification of every installed file (~1.2 GB).
fn verify(root: &Path, pins: &Pins) -> bool {
    let Ok(bytes) = fs::read(root.join("asr-manifest.json")) else {
        return false;
    };
    let Ok(hashes) = serde_json::from_slice::<std::collections::BTreeMap<String, String>>(&bytes)
    else {
        return false;
    };
    let matches = |name: &str, want: &str| digest(&root.join(name)).is_ok_and(|h| h == want);
    REQUIRED
        .iter()
        .all(|n| hashes.get(*n).is_some_and(|h| matches(n, h)))
        && matches("s1.gguf", pins.s1)
        && matches("silero.onnx", pins.vad)
}
fn installed_with(root: &Path, pins: &Pins) -> bool {
    let stamp = root.join(STAMP);
    let current = fingerprints(root);
    // Fast path: nothing changed since the last full verification, so the
    // launch skips re-hashing ~1.2 GB (measured ~1.7 s on this machine).
    if let (Some(now), Ok(bytes)) = (&current, fs::read(&stamp))
        && serde_json::from_slice::<Vec<(u64, i128, u64)>>(&bytes).is_ok_and(|was| was == *now)
    {
        return true;
    }
    let ok = current.is_some() && verify(root, pins);
    let result = if ok {
        serde_json::to_vec(&current)
            .map_err(err)
            .and_then(|v| atomic(&stamp, &v))
    } else {
        match fs::remove_file(&stamp) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(err(e)),
            _ => Ok(()),
        }
    };
    if let Err(e) = result {
        eprintln!("Model verification stamp: {e}")
    }
    ok
}
/// True when every model file is present and matches its pinned digest.
pub fn installed(root: &Path) -> bool {
    installed_with(root, &PINS)
}
pub fn install(root: &Path, mut report: impl FnMut(u64, u64, &str)) -> R<()> {
    fs::create_dir_all(root).map_err(err)?;
    if installed(root) {
        report(TOTAL, TOTAL, "Verifying models");
        return Ok(());
    }
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(900))
        .build()
        .map_err(err)?;
    let archive = root.join("nemotron.tar.bz2");
    fetch(
        &client,
        &archive,
        &format!(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/{ASR}.tar.bz2"
        ),
        475274007,
        ASR_SHA,
        |n| report(n, TOTAL, "Nemotron"),
    )?;
    report(475274007, TOTAL, "Unpacking Nemotron");
    let mut hashes = std::collections::BTreeMap::new();
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(
        File::open(&archive).map_err(err)?,
    ));
    for entry in tar.entries().map_err(err)? {
        let mut entry = entry.map_err(err)?;
        let name = entry
            .path()
            .map_err(err)?
            .file_name()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_owned();
        if !REQUIRED.contains(&name.as_str()) {
            continue;
        }
        if !entry.header().entry_type().is_file()
            || entry.size() > 1024 * 1024 * 1024
            || hashes.contains_key(&name)
        {
            return Err("Invalid model archive member".into());
        }
        let p = root.join(&name);
        let tmp = p.with_extension("extract");
        let mut f = File::create(&tmp).map_err(err)?;
        std::io::copy(&mut entry, &mut f).map_err(err)?;
        f.sync_all().map_err(err)?;
        drop(f);
        fs::rename(tmp, &p).map_err(err)?;
        hashes.insert(name, digest(&p)?);
    }
    if hashes.len() != REQUIRED.len() {
        return Err("Nemotron archive is incomplete".into());
    }
    atomic(
        &root.join("asr-manifest.json"),
        &serde_json::to_vec(&hashes).map_err(err)?,
    )?;
    fetch(
        &client,
        &root.join("s1.gguf"),
        "https://huggingface.co/superwhisper/s1-mini-GGUF/resolve/cc7cf0d8443f3bdbb21d547f83a6a43e0c1b30b9/s1-mini-q4_k_m.gguf",
        484219808,
        S1_SHA,
        |n| report(475274007 + n, TOTAL, "S1-mini by Superwhisper"),
    )?;
    fetch(
        &client,
        &root.join("silero.onnx"),
        "https://huggingface.co/csukuangfj/vad/resolve/af4fcfc9b8305246b1fe2ebcaf248975673166f1/silero_vad.onnx",
        1807522,
        VAD_SHA,
        |n| report(475274007 + 484219808 + n, TOTAL, "Silero VAD"),
    )?;
    // Every artifact was verified against its pin above, so stamp the
    // result instead of re-hashing ~1.1 GB in a second installed() pass.
    stamp_current(root)?;
    if let Err(e) = fs::remove_file(archive) {
        eprintln!("Model archive cleanup: {e}")
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(data: &[u8]) -> String {
        format!("{:x}", Sha256::digest(data))
    }

    #[test]
    fn stamp_skips_rehash_until_a_file_changes() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let mut manifest = std::collections::BTreeMap::new();
        for n in REQUIRED {
            fs::write(root.join(n), n.as_bytes()).unwrap();
            manifest.insert(n.to_string(), sha(n.as_bytes()));
        }
        fs::write(
            root.join("asr-manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        fs::write(root.join("s1.gguf"), b"s1").unwrap();
        fs::write(root.join("silero.onnx"), b"vad").unwrap();
        let (s1, vad) = (sha(b"s1"), sha(b"vad"));
        let pins = Pins {
            s1: Box::leak(s1.into_boxed_str()),
            vad: Box::leak(vad.into_boxed_str()),
        };
        assert!(!root.join(STAMP).exists());
        assert!(installed_with(&root, &pins));
        assert!(root.join(STAMP).exists());
        // Stamp present and nothing changed: verified without hashing, even
        // against pins that would fail a full check.
        let wrong = Pins { s1: "0", vad: "0" };
        assert!(installed_with(&root, &wrong));
        // Any change to a model file invalidates the stamp and forces a
        // full check, which now fails and removes the stamp.
        fs::write(root.join("s1.gguf"), b"tampered").unwrap();
        assert!(!installed_with(&root, &pins));
        assert!(!root.join(STAMP).exists());
        // A missing file is never installed.
        fs::write(root.join("s1.gguf"), b"s1").unwrap();
        assert!(installed_with(&root, &pins));
        fs::remove_file(root.join("tokens.txt")).unwrap();
        assert!(!installed_with(&root, &pins));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stamp_current_marks_files_verified_until_they_change() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        for n in INSTALLED {
            fs::write(root.join(n), n.as_bytes()).unwrap();
        }
        fs::write(root.join("asr-manifest.json"), b"{}").unwrap();
        stamp_current(&root).unwrap();
        // Stamp hit: installed even though the contents would fail a full
        // digest check, exactly like the post-install path relies on.
        let wrong = Pins { s1: "0", vad: "0" };
        assert!(installed_with(&root, &wrong));
        fs::write(root.join("s1.gguf"), b"tampered").unwrap();
        assert!(!installed_with(&root, &wrong));
        assert!(stamp_current(&root).is_ok());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn empty_dir_is_not_installed() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        assert!(!installed(&root));
        fs::remove_dir_all(root).unwrap();
    }
}
