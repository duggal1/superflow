use crate::storage::{R, atomic, err};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};
const S1_SHA: &str = "3b41ebe2502cbd03e811d5d16b022f5ab551eda58d62597d152f89535003c634";
const VAD_SHA: &str = "a35ebf52fd3ce5f1469b2a36158dba761bc47b973ea3382b3186ca15b1f5af28";
const REQUIRED: [&str; 4] = [
    "encoder.int8.onnx",
    "decoder.int8.onnx",
    "joiner.int8.onnx",
    "tokens.txt",
];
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
#[cfg(test)]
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
