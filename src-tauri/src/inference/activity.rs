use crate::{
    audio_publication::Reader,
    audio_spool,
    storage::{R, err},
};
use sherpa_onnx::VoiceActivityDetector;
use std::{
    fs::File,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    time::{Duration, Instant},
};

// Silero owns the recurrent state. Adapt the evidence needed for onset to
// the noise floor. The activity flag never changes the audio sent to ASR.
#[derive(Default)]
struct Activity {
    floor: f32,
    evidence: u32,
    hang: u32,
}
impl Activity {
    fn update(&mut self, detected: bool, frame: &[f32]) -> bool {
        let rms = (frame.iter().map(|x| x * x).sum::<f32>() / frame.len() as f32).sqrt();
        if detected {
            self.evidence += 1;
            let needed = if self.floor > 0.008 && rms < self.floor * 1.8 {
                4
            } else {
                1
            };
            if self.evidence >= needed {
                self.hang = 6
            }
        } else {
            self.floor += 0.04 * (rms - self.floor);
            self.evidence = 0;
            self.hang = self.hang.saturating_sub(1);
        }
        self.hang > 0
    }
}

pub(super) fn read(
    vad: &VoiceActivityDetector,
    dir: &Path,
    done: &AtomicBool,
    publication: Option<&Reader>,
    tx: SyncSender<(Vec<f32>, bool)>,
) -> R<u64> {
    vad.reset();
    let mut state = Activity::default();
    let mut file = None;
    let mut consumed = 0;
    let began = Instant::now();
    let replay = if publication.is_none() {
        audio_spool::checkpoint(dir)?
    } else {
        0
    };
    let mut frame = [0.; 512];
    let mut filled = 0;
    let mut speech = false;
    loop {
        let finished = done.load(Ordering::Acquire) || publication.is_none();
        let available = publication.map_or(replay, Reader::samples);
        if available == 0 && (finished || began.elapsed() > Duration::from_secs(10)) {
            return Err("No durable microphone audio".into());
        }
        while consumed < available {
            if file.is_none() {
                file = Some(File::open(dir.join("audio.asr.f32le")).map_err(err)?)
            }
            let n = (available - consumed).min(1280) as usize;
            let samples =
                audio_spool::read_samples(file.as_mut().ok_or("Missing audio journal")?, n)?;
            for &sample in &samples {
                frame[filled] = sample;
                filled += 1;
                if filled == 512 {
                    vad.accept_waveform(&frame);
                    speech = state.update(vad.detected(), &frame);
                    while !vad.is_empty() {
                        vad.pop()
                    }
                    filled = 0;
                }
            }
            tx.send((samples, speech))
                .map_err(|_| "Recognition stopped")?;
            consumed += n as u64;
        }
        if finished {
            if filled > 0 {
                frame[filled..].fill(0.);
                vad.accept_waveform(&frame)
            }
            vad.flush();
            return Ok(consumed);
        }
        if let Some(reader) = publication {
            reader.wait()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quiet_onset_and_hangover() {
        let mut activity = Activity::default();
        assert!(activity.update(true, &[0.0001; 512]));
        for _ in 0..5 {
            assert!(activity.update(false, &[0.; 512]))
        }
        assert!(!activity.update(false, &[0.; 512]));
    }
    #[test]
    fn noisy_onset_needs_sustained_detection() {
        let mut activity = Activity::default();
        for _ in 0..80 {
            assert!(!activity.update(false, &[0.03; 512]))
        }
        for _ in 0..3 {
            assert!(!activity.update(true, &[0.035; 512]))
        }
        assert!(activity.update(true, &[0.035; 512]));
    }
}
