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
pub fn installed(root: &Path) -> bool {
    let marker = root.join("asr-manifest.json");
    let Ok(bytes) = fs::read(marker) else {
        return false;
    };
    let Ok(hashes) = serde_json::from_slice::<std::collections::BTreeMap<String, String>>(&bytes)
    else {
        return false;
    };
    REQUIRED.iter().all(|n| {
        hashes
            .get(*n)
            .is_some_and(|h| digest(&root.join(n)).is_ok_and(|actual| actual == *h))
    }) && digest(&root.join("s1.gguf")).is_ok_and(|h| h == S1_SHA)
        && digest(&root.join("silero.onnx")).is_ok_and(|h| h == VAD_SHA)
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
    if !installed(root) {
        return Err("Installed models failed verification".into());
    }
    if let Err(e) = fs::remove_file(archive) {
        eprintln!("Model archive cleanup: {e}")
    }
    Ok(())
}
