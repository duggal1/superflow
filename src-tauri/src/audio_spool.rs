//! A disk-backed queue. The writer is independent of inference; only synced
//! samples become visible to the reader. Original mono PCM and source PTS
//! survive an interrupted process. No unbounded in-memory inference queue.
use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub struct Spool {
    raw: File,
    pcm: File,
    pub samples: u64,
    scratch: Vec<u8>,
    last_full_sync: std::cell::Cell<Option<std::time::Instant>>,
    clip: crate::audio::ClipStats,
}
impl Spool {
    pub fn create(dir: &Path) -> Result<Self, String> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(err)?;
        }
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let raw = opts.open(dir.join("audio.source.pcm")).map_err(err)?;
        let pcm = opts.open(dir.join("audio.asr.f32le")).map_err(err)?;
        Ok(Self {
            raw,
            pcm,
            samples: 0,
            scratch: Vec::with_capacity(131072),
            last_full_sync: std::cell::Cell::new(None),
            clip: crate::audio::ClipStats::default(),
        })
    }
    pub fn append(
        &mut self,
        source: &[f32],
        rate: f64,
        pts: f64,
        conditioned: &[f32],
    ) -> Result<(), String> {
        self.append_source(source, rate, pts)?;
        self.append_conditioned(conditioned)
    }
    pub fn append_source(&mut self, source: &[f32], rate: f64, pts: f64) -> Result<(), String> {
        if !rate.is_finite()
            || !(16000. ..=192000.).contains(&rate)
            || !pts.is_finite()
            || source.is_empty()
            || source.len() > 1_000_000
        {
            return Err("Invalid audio packet".into());
        }
        self.raw
            .write_all(&rate.to_le_bytes())
            .and_then(|_| self.raw.write_all(&pts.to_le_bytes()))
            .and_then(|_| self.raw.write_all(&(source.len() as u32).to_le_bytes()))
            .map_err(err)?;
        self.scratch.clear();
        self.scratch
            .extend(source.iter().flat_map(|x| x.to_le_bytes()));
        self.raw.write_all(&self.scratch).map_err(err)?;
        Ok(())
    }
    pub fn append_conditioned(&mut self, conditioned: &[f32]) -> Result<(), String> {
        self.scratch.clear();
        self.scratch
            .extend(conditioned.iter().flat_map(|x| x.to_le_bytes()));
        self.pcm.write_all(&self.scratch).map_err(err)?;
        self.samples = self
            .samples
            .checked_add(conditioned.len() as u64)
            .ok_or("Audio sample count overflow")?;
        Ok(())
    }
    pub fn sync(&self, dir: &Path) -> Result<u64, String> {
        self.raw
            .sync_data()
            .and_then(|_| self.pcm.sync_data())
            .map_err(err)?;
        // Periodically request a hardware-cache flush as well as ordinary data sync.
        #[cfg(target_os = "macos")]
        {
            use std::os::fd::AsRawFd;
            if self
                .last_full_sync
                .get()
                .map_or(true, |t| t.elapsed() >= std::time::Duration::from_secs(5))
            {
                for file in [&self.raw, &self.pcm] {
                    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_FULLFSYNC) } == -1 {
                        return Err(err(std::io::Error::last_os_error()));
                    }
                }
                self.last_full_sync.set(Some(std::time::Instant::now()));
            }
        }
        let mut checkpoint = serde_json::json!({"samples":self.samples,"source_bytes":self.raw.metadata().map_err(err)?.len(),"rate":16000});
        // Additive level/clip accounting for the "too loud" hint; existing readers
        // index only samples/source_bytes/rate and ignore these fields.
        if self.clip.input_samples > 0 {
            if let Some(o) = checkpoint.as_object_mut() {
                o.insert(
                    "clipped_samples".into(),
                    serde_json::json!(self.clip.input_clipped),
                );
                o.insert(
                    "input_samples".into(),
                    serde_json::json!(self.clip.input_samples),
                );
                o.insert("input_peak".into(), serde_json::json!(self.clip.input_peak));
                o.insert(
                    "output_peak".into(),
                    serde_json::json!(self.clip.output_peak),
                );
                o.insert("too_loud".into(), serde_json::json!(self.clip.too_loud()));
            }
        }
        crate::storage::atomic(
            &dir.join("audio.checkpoint.json"),
            &serde_json::to_vec(&checkpoint).map_err(err)?,
        )?;
        Ok(self.samples)
    }
    pub fn set_clip_stats(&mut self, clip: crate::audio::ClipStats) {
        self.clip = clip
    }
}
pub fn read_samples(file: &mut File, n: usize) -> Result<Vec<f32>, String> {
    let mut bytes = vec![0; n.checked_mul(4).ok_or("Audio read overflow")?];
    file.read_exact(&mut bytes).map_err(err)?;
    Ok(bytes
        .chunks_exact(4)
        .map(|v| f32::from_le_bytes([v[0], v[1], v[2], v[3]]))
        .collect())
}
pub fn checkpoint(dir: &Path) -> Result<u64, String> {
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("audio.checkpoint.json")).map_err(err)?)
            .map_err(err)?;
    let n = v["samples"].as_u64().ok_or("Invalid audio checkpoint")?;
    let source_bytes = v["source_bytes"]
        .as_u64()
        .ok_or("Invalid source checkpoint")?;
    if v["rate"].as_u64() != Some(16000)
        || source_bytes
            > std::fs::metadata(dir.join("audio.source.pcm"))
                .map_err(err)?
                .len()
        || n.checked_mul(4).ok_or("Audio checkpoint overflow")?
            > std::fs::metadata(dir.join("audio.asr.f32le"))
                .map_err(err)?
                .len()
    {
        return Err("Incomplete audio checkpoint".into());
    }
    Ok(n)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn durable_prefix() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Spool::create(&dir).unwrap();
        s.append(&[0.1, 0.2], 48000., 123., &[0.2]).unwrap();
        assert_eq!(s.sync(&dir).unwrap(), 1);
        s.append(&[0.3], 48000., 124., &[0.3]).unwrap();
        assert_eq!(checkpoint(&dir).unwrap(), 1);
        assert_eq!(
            read_samples(&mut File::open(dir.join("audio.asr.f32le")).unwrap(), 1).unwrap(),
            vec![0.2]
        );
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

// Packet framing is the existing on-disk format: rate(f64), PTS(f64), count(u32), mono f32.
// Scan without allocating sample buffers. Ignore only a physically incomplete tail;
// an invalid complete header is corruption, not an excuse to skip arbitrary bytes.
const HEADER: u64 = 20;
fn packet_header(file: &mut File) -> Result<(f64, f64, usize), String> {
    let mut header = [0u8; 20];
    file.read_exact(&mut header).map_err(err)?;
    let rate = f64::from_le_bytes(header[0..8].try_into().unwrap());
    let pts = f64::from_le_bytes(header[8..16].try_into().unwrap());
    let n = u32::from_le_bytes(header[16..20].try_into().unwrap()) as usize;
    if !(16000. ..=192000.).contains(&rate) || !pts.is_finite() || n == 0 || n > 1_000_000 {
        return Err("Invalid raw audio packet header".into());
    }
    Ok((rate, pts, n))
}
pub fn raw_prefix(dir: &Path) -> Result<u64, String> {
    let mut file = File::open(dir.join("audio.source.pcm")).map_err(err)?;
    let len = file.metadata().map_err(err)?.len();
    let mut end = 0u64;
    while len - end >= HEADER {
        let (_, _, n) = packet_header(&mut file)?;
        let next = end + HEADER + n as u64 * 4;
        if next > len {
            break;
        }
        file.seek(SeekFrom::Start(next)).map_err(err)?;
        end = next;
    }
    Ok(end)
}
pub fn checkpoint_source_bytes(dir: &Path) -> Result<u64, String> {
    checkpoint(dir)?;
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("audio.checkpoint.json")).map_err(err)?)
            .map_err(err)?;
    v["source_bytes"]
        .as_u64()
        .ok_or("Invalid source checkpoint".into())
}
pub struct RawReader {
    file: File,
    end: u64,
    pos: u64,
}
impl RawReader {
    pub fn open(dir: &Path, end: u64) -> Result<Self, String> {
        if end > raw_prefix(dir)? {
            return Err("Raw audio prefix changed".into());
        }
        Ok(Self {
            file: File::open(dir.join("audio.source.pcm")).map_err(err)?,
            end,
            pos: 0,
        })
    }
    pub fn next_packet(&mut self) -> Result<Option<(Vec<f32>, f64)>, String> {
        if self.pos == self.end {
            return Ok(None);
        }
        if self.end - self.pos < HEADER {
            return Err("Incomplete raw header".into());
        }
        let (rate, _, n) = packet_header(&mut self.file)?;
        let next = self.pos + HEADER + n as u64 * 4;
        if next > self.end {
            return Err("Incomplete raw payload".into());
        }
        let samples = read_samples(&mut self.file, n)?;
        self.pos = next;
        Ok(Some((samples, rate)))
    }
}

#[cfg(test)]
mod raw_tests {
    use super::*;
    #[test]
    fn every_torn_tail_recovers_maximal_complete_packet() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let mut spool = Spool::create(&dir).unwrap();
        spool.append(&[0.1, 0.2], 48000., 0., &[0.1]).unwrap();
        spool.sync(&dir).unwrap();
        spool.append(&[0.3, 0.4, 0.5], 48000., 1., &[0.3]).unwrap();
        drop(spool);
        let path = dir.join("audio.source.pcm");
        let data = std::fs::read(&path).unwrap();
        for len in 0..=data.len() {
            std::fs::write(&path, &data[..len]).unwrap();
            let expected = if len == data.len() {
                60
            } else if len >= 28 {
                28
            } else {
                0
            };
            assert_eq!(raw_prefix(&dir).unwrap(), expected, "cut {len}");
            let mut reader = RawReader::open(&dir, expected).unwrap();
            assert_eq!(reader.next_packet().unwrap().is_some(), expected > 0);
            assert_eq!(reader.next_packet().unwrap().is_some(), expected == 60);
            assert!(reader.next_packet().unwrap().is_none());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn invalid_header_is_not_silently_skipped() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("audio.source.pcm"), [0u8; 20]).unwrap();
        assert!(raw_prefix(&dir).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

// Rebuild conditioned PCM from the maximal complete original packet prefix.
// The raw journal is never edited. A torn packet cannot silently become speech.
pub fn reconstruct(dir: &Path) -> Result<u64, String> {
    use std::io::BufWriter;
    let end = raw_prefix(dir)?;
    if end == 0 {
        return Err("No complete raw audio packets".into());
    }
    let mut reader = RawReader::open(dir, end)?;
    let tmp = dir.join("audio.rebuild.tmp");
    let mut output = BufWriter::new(File::create(&tmp).map_err(err)?);
    let mut pipeline = crate::audio::Pipeline::default();
    let mut samples = 0u64;
    let mut conditioned = Vec::new();
    while let Some((mut block, rate)) = reader.next_packet()? {
        conditioned.clear();
        pipeline.process(&mut block, rate, &mut conditioned);
        for value in &conditioned {
            output.write_all(&value.to_le_bytes()).map_err(err)?
        }
        samples = samples
            .checked_add(conditioned.len() as u64)
            .ok_or("Audio count overflow")?;
    }
    output.flush().map_err(err)?;
    output.get_ref().sync_all().map_err(err)?;
    drop(output);
    std::fs::rename(&tmp, dir.join("audio.asr.f32le")).map_err(err)?;
    let clip = pipeline.clip_stats();
    crate::storage::atomic(&dir.join("audio.checkpoint.json"),&serde_json::to_vec(&serde_json::json!({"samples":samples,"source_bytes":end,"rate":16000,"clipped_samples":clip.input_clipped,"input_samples":clip.input_samples,"input_peak":clip.input_peak,"output_peak":clip.output_peak,"too_loud":clip.too_loud()})).map_err(err)?)?;
    Ok(samples)
}
#[cfg(test)]
mod replay_tests {
    use super::*;
    #[test]
    fn replay_ignores_torn_tail_and_is_idempotent() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let mut spool = Spool::create(&dir).unwrap();
        let data = vec![0.01; 4800];
        spool.append_source(&data, 48000., 0.).unwrap();
        drop(spool);
        let mut file = OpenOptions::new()
            .append(true)
            .open(dir.join("audio.source.pcm"))
            .unwrap();
        file.write_all(&[1, 2, 3]).unwrap();
        drop(file);
        assert_eq!(reconstruct(&dir).unwrap(), 1600);
        let bytes = std::fs::read(dir.join("audio.asr.f32le")).unwrap();
        assert_eq!(reconstruct(&dir).unwrap(), 1600);
        assert_eq!(bytes, std::fs::read(dir.join("audio.asr.f32le")).unwrap());
        assert_eq!(checkpoint(&dir).unwrap(), 1600);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
