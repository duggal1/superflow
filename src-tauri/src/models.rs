use crate::storage::{R, err};
use reqwest::{
    StatusCode,
    blocking::Client,
    header::{CONTENT_RANGE, RANGE},
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
    time::Duration,
};

#[path = "models/legacy.rs"]
pub mod legacy;

pub const VERSION: &str = "nemotron-en-v1";
const ASR: &str = "csukuangfj2/sherpa-onnx-nemotron-speech-streaming-en-0.6b-560ms-int8-2026-04-25/resolve/52056fdc070914a48dcd68b31b44d6a6f5b85902";
struct Artifact {
    repo: &'static str,
    name: &'static str,
    size: u64,
    sha: &'static str,
    group: usize,
}
const FILES: [Artifact; 6] = [
    Artifact {
        repo: ASR,
        name: "encoder.int8.onnx",
        size: 652916849,
        sha: "7d932213491ad355c6e5576705dc3494731a52af87d7a1b954559340147909d8",
        group: 0,
    },
    Artifact {
        repo: ASR,
        name: "decoder.int8.onnx",
        size: 7257753,
        sha: "0be9702c2f427a2b6bb241d298e0d3836a558de1f5b9fd3018f1cce6e2b3fa98",
        group: 0,
    },
    Artifact {
        repo: ASR,
        name: "joiner.int8.onnx",
        size: 1735862,
        sha: "a35eac38a22ebceb04d230ed7afe0d68f446ba6914a036b97f14fece95967e23",
        group: 0,
    },
    Artifact {
        repo: ASR,
        name: "tokens.txt",
        size: 8952,
        sha: "dc0b4584ab2e4ddbf888425c076c61b736e7356a015250db7d307e6f1a8188ff",
        group: 0,
    },
    Artifact {
        repo: "OpenWhispr/openwhispr-text-edit-0.8b-GGUF/resolve/10d3c105d746f24f3ea7e18b151fef77ef62a39b",
        name: "openwhispr-text-edit-0.8b-v1-Q4_K_M.gguf",
        size: 529297728,
        sha: "ff8c0e370a6be9cc4e0cc7937fe2cc14a3257a657d73e72c688e6de5248733a2",
        group: 1,
    },
    Artifact {
        repo: "runanywhere/silero-vad-v5/resolve/38a8e93669ea8fd4dd5d693bc90d86b7b667d36d",
        name: "silero_vad.onnx",
        size: 2327524,
        sha: "1a153a22f4509e292a94e67d6f9b85e8deb25b4988682b7e174c65279d8788e3",
        group: 2,
    },
];
fn valid(path: &Path, a: &Artifact) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    if file.metadata().map(|m| m.len()).ok() != Some(a.size) {
        return false;
    }
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash).is_ok() && format!("{:x}", hash.finalize()) == a.sha
}
pub fn installed(root: &Path) -> bool {
    FILES
        .iter()
        .all(|a| valid(&root.join(VERSION).join(a.name), a))
}
fn transfer(client: &Client, dir: &Path, a: &Artifact, progress: &impl Fn(u64)) -> R<()> {
    let url = format!("https://huggingface.co/{}/{}", a.repo, a.name);
    download(client, dir, a, &url, progress)
}
fn download(
    client: &Client,
    dir: &Path,
    a: &Artifact,
    url: &str,
    progress: &impl Fn(u64),
) -> R<()> {
    let path = dir.join(a.name);
    if valid(&path, a) {
        progress(a.size);
        return Ok(());
    }
    let part = path.with_extension("part");
    let mut offset = part.metadata().map(|m| m.len()).unwrap_or(0);
    if offset == a.size && valid(&part, a) {
        fs::rename(part, path).map_err(err)?;
        progress(a.size);
        return Ok(());
    }
    if offset >= a.size {
        fs::remove_file(&part).map_err(err)?;
        offset = 0
    }
    let mut req = client.get(url);
    if offset > 0 {
        req = req.header(RANGE, format!("bytes={offset}-"))
    }
    let mut response = req.send().map_err(|e| err(e.without_url()))?;
    match response.status() {
        StatusCode::OK => offset = 0,
        StatusCode::PARTIAL_CONTENT => {
            let expected = format!("bytes {offset}-{}/{}", a.size - 1, a.size);
            if response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                != Some(expected.as_str())
            {
                return Err("Invalid resume range".into());
            }
        }
        status => return Err(format!("Model server returned {status}")),
    }
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .append(offset > 0)
        .truncate(offset == 0)
        .open(&part)
        .map_err(err)?;
    let mut buffer = [0; 65536];
    loop {
        let n = response.read(&mut buffer).map_err(err)?;
        if n == 0 {
            break;
        }
        offset += n as u64;
        if offset > a.size {
            return Err("Download exceeds pinned size".into());
        }
        file.write_all(&buffer[..n]).map_err(err)?;
        progress(offset.min(a.size - 1));
    }
    file.sync_all().map_err(err)?;
    if offset != a.size {
        return Err("Incomplete model download".into());
    }
    if !valid(&part, a) {
        fs::remove_file(part).map_err(err)?;
        return Err("Model checksum mismatch".into());
    }
    fs::rename(part, path).map_err(err)?;
    progress(a.size);
    Ok(())
}
pub fn install(root: &Path, mut report: impl FnMut(u64, u64, [u64; 3])) -> R<()> {
    fs::create_dir_all(root).map_err(err)?;
    let lock = File::create(root.join("install.lock")).map_err(err)?;
    lock.try_lock().map_err(err)?;
    let total = FILES.iter().map(|a| a.size).sum();
    let target = root.join(VERSION);
    let stage = root.join(format!("{VERSION}.partial"));
    if installed(root) {
        report(total, total, group_bytes(&FILES.each_ref().map(|a| a.size)));
        return Ok(());
    }
    fs::create_dir_all(&stage).map_err(err)?;
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(1800))
        .build()
        .map_err(err)?;
    std::thread::scope(|scope| -> R<()> {
        let (tx, rx) = std::sync::mpsc::sync_channel(32);
        let mut jobs = Vec::new();
        for (index, a) in FILES.iter().enumerate() {
            let tx = tx.clone();
            let (client, dir) = (&client, &stage);
            jobs.push(scope.spawn(move || {
                let mut attempts = 0;
                loop {
                    let result = transfer(client, dir, a, &|bytes| {
                        let _ = tx.send((index, bytes));
                    });
                    attempts += 1;
                    if result.is_ok() || attempts == 3 {
                        return result.map_err(|e| format!("{}: {e}", a.name));
                    }
                    std::thread::sleep(Duration::from_millis(500 * attempts));
                }
            }));
        }
        drop(tx);
        let mut counts = [0; 6];
        for (index, n) in rx {
            counts[index] = n;
            report(counts.iter().sum(), total, group_bytes(&counts))
        }
        for job in jobs {
            job.join().map_err(|_| "Download worker stopped")??
        }
        Ok(())
    })?;
    if target.exists() {
        fs::remove_dir_all(&target).map_err(err)?
    }
    fs::rename(stage, target).map_err(err)?;
    File::open(root).and_then(|d| d.sync_all()).map_err(err)
}
fn group_bytes(counts: &[u64; 6]) -> [u64; 3] {
    let mut groups = [0; 3];
    for (a, n) in FILES.iter().zip(counts) {
        groups[a.group] += n
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    const SAMPLE: Artifact = Artifact {
        repo: "local",
        name: "fixture.onnx",
        size: 3,
        sha: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        group: 0,
    };

    fn fixture(reply: &'static str, expected: Option<&str>) {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("fixture.part"), b"a").unwrap();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/fixture", server.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut bytes = [0; 2048];
            let n = socket.read(&mut bytes).unwrap();
            assert!(
                String::from_utf8_lossy(&bytes[..n])
                    .to_lowercase()
                    .contains("range: bytes=1-")
            );
            socket.write_all(reply.as_bytes()).unwrap();
        });
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let result = download(&client, &dir, &SAMPLE, &url, &|_| {});
        thread.join().unwrap();
        let path = dir.join(SAMPLE.name);
        if let Some(e) = expected {
            assert!(result.unwrap_err().contains(e));
            assert!(!path.exists());
        } else {
            result.unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"abc");
            assert!(!dir.join("fixture.part").exists());
        }
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn range_resume_and_full_restart() {
        fixture(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 1-2/3\r\nContent-Length: 2\r\n\r\nbc",
            None,
        );
        fixture("HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc", None);
    }
    #[test]
    fn rejects_incorrect_offset_and_digest() {
        fixture(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-1/3\r\nContent-Length: 2\r\n\r\nbc",
            Some("range"),
        );
        fixture(
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nxyz",
            Some("checksum"),
        );
    }
    #[test]
    fn concurrent_installer_is_excluded() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        let lock = File::create(dir.join("install.lock")).unwrap();
        lock.try_lock().unwrap();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| assert!(install(&dir, |_, _, _| panic!()).is_err()));
            }
        });
        assert!(!dir.join(VERSION).exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
