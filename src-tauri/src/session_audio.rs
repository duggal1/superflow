//! Session-boundary audio: pre-roll backtrack, post-roll hang and flush
//! padding. Pure, sample-domain helpers shared by live capture
//! (`capture.rs`), the ASR flush (`inference.rs`) and the offline
//! onset/tail sweep harness (`tests/onset_tail_sweep.rs`).
//!
//! Nothing here discards audio between the microphone and ASR. These
//! helpers only decide how much already-captured audio to ATTACH at a
//! session boundary and how long to keep capturing after key-release.
//! Speech-activity inputs are metadata only: they can extend capture or
//! pad, never gate or trim speech the recognizer should see.
use std::collections::VecDeque;
use std::time::Instant;

pub const SR: usize = 16000;
pub const RING_MAX_MS: u64 = 1600;
/// Never attach more than this much pre-trigger audio to a session.
pub const MAX_BACKTRACK_MS: u64 = 800;
/// Always attach at least this much pre-trigger audio when available
/// (room tone gives the recognizer leading context either way).
pub const MIN_HOLD_MS: u64 = 250;
/// Extra samples kept before the detected speech onset. Sized from
/// the v2 sweep: with 40 ms the segment's leading room tone shrinks
/// to 40-50 ms once trigger lateness exceeds ~200 ms and the
/// recognizer mishears the first word (0/26 at offsets >= +200 ms);
/// at >=100 ms leading tone first-word recall was perfect. 160 ms
/// keeps >=100 ms leading tone for lateness up to ~640 ms within the
/// 800 ms backtrack cap (at the cap leading tone necessarily shrinks).
pub const PAD_MS: u64 = 160;
/// Keep capturing at least this long after key-release.
pub const POST_ROLL_MIN_MS: u64 = 300;
/// Absolute cap on post-release capture, however active speech is.
pub const POST_ROLL_MAX_MS: u64 = 600;
/// Trailing decoder flush length, matching the historical 4800 samples.
pub const FLUSH_SAMPLES: usize = 4800;
const FRAME: usize = 160; // 10 ms at 16 kHz

pub fn ms_to_samples(ms: f64) -> usize {
    (ms.max(0.0) * SR as f64 / 1000.0).round() as usize
}

/// Bounded ring of conditioned 16 kHz samples captured while idle.
/// `take_segment` drains the whole ring so one session's tail can never
/// leak into the next session's pre-roll (back-to-back dictation).
pub struct PreRoll {
    buf: VecDeque<f32>,
    cap: usize,
}
impl Default for PreRoll {
    fn default() -> Self {
        Self::new()
    }
}
impl PreRoll {
    pub fn new() -> Self {
        Self {
            buf: VecDeque::new(),
            cap: ms_to_samples(RING_MAX_MS as f64),
        }
    }
    pub fn push(&mut self, samples: &[f32]) {
        self.buf.extend(samples.iter().copied());
        while self.buf.len() > self.cap {
            self.buf.pop_front();
        }
    }
    #[allow(dead_code)] // used by tests; tap uses snapshot/take_segment
    pub fn len(&self) -> usize {
        self.buf.len()
    }
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }
    pub fn clear(&mut self) {
        self.buf.clear();
    }
    pub fn snapshot(&self) -> Vec<f32> {
        self.buf.iter().copied().collect()
    }
    /// Compute the backtrack segment for a trigger that fired
    /// `lateness_ms` after the event actually happened (handler time
    /// minus event timestamp, clamped), then drain the ring.
    pub fn take_segment(&mut self, lateness_ms: f64) -> Vec<f32> {
        let seg = backtrack_segment(&self.snapshot(), lateness_ms);
        self.buf.clear();
        seg
    }
}

fn frame_rms(samples: &[f32]) -> Vec<f32> {
    samples
        .chunks(FRAME)
        .map(|f| (f.iter().map(|x| x * x).sum::<f32>() / f.len() as f32).sqrt())
        .collect()
}

fn percentile(mut values: Vec<f32>, q: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    let idx = ((values.len() - 1) as f32 * q).round() as usize;
    values[idx.min(values.len() - 1)]
}

/// Speech-ish threshold from the segment's own noise floor. Metadata
/// only: used to find where attached speech starts, never to drop it.
fn speech_threshold(frames: &[f32]) -> f32 {
    let noise = percentile(frames.to_vec(), 0.25);
    // Cap the relative term: on an all-speech segment the "noise"
    // percentile IS speech level, and 3x it would classify every
    // frame inactive. 0.015 sits above conditioned room tone and
    // below conditioned speech in practice.
    (noise * 3.0).max(0.0012).min(0.015)
}

/// Index (sample offset into `cand`) of the first frame of the speech
/// run that reaches the end of the segment, allowing up to 30 ms of
/// trailing quiet and 50 ms gaps inside the run. `None` if the segment
/// ends in quiet (word already finished before the trigger).
fn onset_at_end(cand: &[f32]) -> Option<usize> {
    let frames = frame_rms(cand);
    if frames.is_empty() {
        return None;
    }
    let thresh = speech_threshold(&frames);
    let mut run_start: Option<usize> = None;
    let mut gap = 0usize;
    let mut trailing = 0usize;
    for i in (0..frames.len()).rev() {
        if frames[i] > thresh {
            run_start = Some(i);
            gap = 0;
        } else if run_start.is_some() {
            gap += 1;
            if gap > 5 {
                break;
            }
        } else {
            trailing += 1;
            if trailing > 3 {
                break;
            }
        }
    }
    run_start.map(|f| f * FRAME)
}

/// Choose the pre-trigger audio to prepend to a session. At most
/// `MAX_BACKTRACK_MS`, at least `MIN_HOLD_MS` (when that much exists),
/// extended back to the speech onset (minus `PAD_MS`) when continuous
/// speech was already under way at the trigger, and at least far
/// enough back to cover the trigger lateness itself.
pub fn backtrack_segment(pre: &[f32], lateness_ms: f64) -> Vec<f32> {
    if pre.is_empty() {
        return Vec::new();
    }
    let max_n = ms_to_samples(MAX_BACKTRACK_MS as f64).min(pre.len());
    let cand = &pre[pre.len() - max_n..];
    let lateness = if lateness_ms.is_finite() {
        lateness_ms.clamp(0.0, MAX_BACKTRACK_MS as f64)
    } else {
        0.0
    };
    let wanted_ms = (MIN_HOLD_MS as f64).max(lateness + PAD_MS as f64);
    let mut start = cand
        .len()
        .saturating_sub(ms_to_samples(wanted_ms).min(cand.len()));
    if let Some(onset) = onset_at_end(cand) {
        start = start.min(onset.saturating_sub(ms_to_samples(PAD_MS as f64)));
    }
    cand[start..].to_vec()
}

/// Pre-roll segment followed by live capture: the exact sample sequence
/// a session spool receives under the fixed boundary rules.
#[allow(dead_code)] // production-semantics helper, exercised by unit tests + harness docs
pub fn assemble(pre: &[f32], live: &[f32], lateness_ms: f64) -> Vec<f32> {
    let mut out = backtrack_segment(pre, lateness_ms);
    out.extend_from_slice(live);
    out
}

/// Pure post-roll predicate: keep capturing after key-release for at
/// least `POST_ROLL_MIN_MS`, longer (to the `POST_ROLL_MAX_MS` cap)
/// while speech is still active. `elapsed_ms` is measured from the
/// release being honoured, not from session start.
pub fn post_roll_continue(elapsed_ms: f64, speech_active: bool) -> bool {
    elapsed_ms < POST_ROLL_MIN_MS as f64 || (elapsed_ms < POST_ROLL_MAX_MS as f64 && speech_active)
}

/// Wall-clock post-roll state for the live capture loop.
pub struct PostRoll {
    since: Option<Instant>,
}
impl Default for PostRoll {
    fn default() -> Self {
        Self::new()
    }
}
impl PostRoll {
    pub fn new() -> Self {
        Self { since: None }
    }
    /// Call once per capture-loop iteration after stop is requested.
    /// Returns true while capture should continue into the spool.
    pub fn poll(&mut self, speech_active: bool) -> bool {
        let t = *self.since.get_or_insert_with(Instant::now);
        post_roll_continue(t.elapsed().as_secs_f64() * 1000.0, speech_active)
    }
}

/// Offline twin of `PostRoll::poll`: how many samples of the audio that
/// follows key-release the hang would capture. Frame = 10 ms; a frame
/// counts as speech-active by the same relative rule as the onset scan.
#[allow(dead_code)] // used by tests/harness; tap uses PostRoll::poll
pub fn post_roll_cut(after: &[f32]) -> usize {
    if after.is_empty() {
        return 0;
    }
    let frames = frame_rms(after);
    let thresh = speech_threshold(&frames);
    for (i, rms) in frames.iter().enumerate() {
        let elapsed_ms = (i + 1) as f64 * FRAME as f64 * 1000.0 / SR as f64;
        if !post_roll_continue(elapsed_ms, *rms > thresh) {
            return ((i + 1) * FRAME).min(after.len());
        }
    }
    after.len()
}

/// Noise-floor dither for the final partial-chunk flush. Estimates the
/// session's own floor from the quietest quarter of the last second of
/// consumed audio, clamps it to a sane band, and fills with
/// deterministic white noise at that RMS instead of hard digital zeros
/// (a zero step at the tail reads as an abrupt ending to the encoder).
/// The padding is decoder-only: never journaled, counted or played.
pub fn flush_padding(tail: &[f32], n: usize) -> Vec<f32> {
    let window = &tail[tail.len().saturating_sub(SR)..];
    let floor = if window.is_empty() {
        0.0008
    } else {
        percentile(frame_rms(window), 0.25).clamp(0.0002, 0.0030)
    };
    let amp = floor * 1.732_050_8; // uniform noise RMS = amp/sqrt(3)
    let mut state: u64 =
        0x9E37_79B9_7F4A_7C15 ^ (tail.len() as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    for &x in tail.iter().rev().take(4) {
        state ^= x.to_bits() as u64;
        state = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
    }
    let mut next = move || {
        // xorshift64 star; deterministic for a given tail.
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let v = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
        ((v >> 40) as f32 / (1u64 << 24) as f32) - 1.0
    };
    let mut out: Vec<f32> = (0..n).map(|_| next() * amp).collect();
    if let (Some(&last), Some(first)) = (tail.last(), out.first_mut()) {
        *first = (last + *first) * 0.5;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet(n: usize) -> Vec<f32> {
        // deterministic low room tone, RMS ~0.001
        (0..n)
            .map(|i| if i % 2 == 0 { 0.001 } else { -0.001 })
            .collect()
    }
    fn speech(n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| {
                (0.2 * (2.0 * std::f64::consts::PI * 200.0 * i as f64 / SR as f64).sin()) as f32
            })
            .collect()
    }
    fn rms(v: &[f32]) -> f32 {
        (v.iter().map(|x| x * x).sum::<f32>() / v.len().max(1) as f32).sqrt()
    }

    #[test]
    fn backtrack_attaches_speech_onset_with_pad() {
        // 1100 ms quiet, then 500 ms speech; trigger fires at speech end.
        let mut pre = quiet(ms_to_samples(1100.0));
        pre.extend(speech(ms_to_samples(500.0)));
        let seg = backtrack_segment(&pre, 500.0);
        let onset_pos = ms_to_samples(1100.0);
        // first pre sample: quiet or speech, but speech onset sample must be inside
        let rel = onset_pos - (pre.len() - seg.len());
        assert!(
            seg.len() >= ms_to_samples(500.0),
            "seg {}ms",
            seg.len() * 1000 / SR
        );
        assert!(
            rel < seg.len() && rms(&seg[rel..rel + FRAME]) > 0.05,
            "onset at rel {rel}"
        );
        assert!(seg.len() <= ms_to_samples(MAX_BACKTRACK_MS as f64));
    }

    #[test]
    fn backtrack_min_hold_when_no_speech_yet() {
        let pre = quiet(ms_to_samples(1600.0));
        let seg = backtrack_segment(&pre, 0.0);
        assert_eq!(seg.len(), ms_to_samples(MIN_HOLD_MS as f64));
    }

    #[test]
    fn backtrack_caps_at_max_and_clamps_lateness() {
        let mut pre = speech(ms_to_samples(1600.0));
        let seg = backtrack_segment(&pre, 5000.0);
        assert_eq!(seg.len(), ms_to_samples(MAX_BACKTRACK_MS as f64));
        assert!(backtrack_segment(&pre, f64::NAN).len() <= ms_to_samples(MAX_BACKTRACK_MS as f64));
        pre.clear();
        assert!(backtrack_segment(&pre, 100.0).is_empty());
    }

    #[test]
    fn backtrack_covers_lateness_even_without_detected_onset() {
        let pre = quiet(ms_to_samples(1600.0));
        let seg = backtrack_segment(&pre, 600.0);
        assert_eq!(seg.len(), ms_to_samples(760.0)); // lateness + PAD160, above min hold
    }

    #[test]
    fn ring_evicts_oldest_beyond_cap() {
        let mut r = PreRoll::new();
        r.push(&vec![0.5f32; ms_to_samples(1600.0)]);
        r.push(&vec![0.25f32; ms_to_samples(400.0)]);
        assert_eq!(r.len(), ms_to_samples(RING_MAX_MS as f64));
        assert_eq!(r.snapshot()[0], 0.5);
        assert_eq!(r.snapshot()[r.len() - 1], 0.25);
    }

    #[test]
    fn take_segment_drains_so_next_session_cannot_leak() {
        let mut r = PreRoll::new();
        let mut loud = speech(ms_to_samples(500.0));
        r.push(&loud);
        let seg = r.take_segment(500.0);
        assert!(!seg.is_empty());
        assert!(r.is_empty());
        // 200 ms gap after the previous session, then next trigger:
        r.push(&quiet(ms_to_samples(200.0)));
        let seg2 = r.take_segment(0.0);
        assert!(
            seg2.iter().all(|x| x.abs() < 0.05),
            "previous speech leaked: {:?}",
            seg2.iter().fold(0f32, |m, x| m.max(x.abs()))
        );
        loud.clear();
    }

    #[test]
    fn post_roll_predicate_table() {
        assert!(post_roll_continue(0.0, false));
        assert!(post_roll_continue(299.0, false));
        assert!(!post_roll_continue(300.0, false));
        assert!(post_roll_continue(300.0, true));
        assert!(post_roll_continue(599.0, true));
        assert!(!post_roll_continue(600.0, true));
        assert!(!post_roll_continue(1000.0, true));
    }

    #[test]
    fn post_roll_cut_min_hold_and_speech_extension() {
        // speech ends 200 ms after release: min hang 300 ms wins.
        let mut after = speech(ms_to_samples(200.0));
        after.extend(quiet(ms_to_samples(800.0)));
        assert_eq!(post_roll_cut(&after), ms_to_samples(300.0));
        // speech still active at 500 ms: extended past it, stops at the
        // first quiet frame boundary after the 500 ms mark (510 ms).
        let mut after = speech(ms_to_samples(500.0));
        after.extend(quiet(ms_to_samples(800.0)));
        assert_eq!(post_roll_cut(&after), ms_to_samples(510.0));
        // speech forever: hard cap 600 ms.
        let after = speech(ms_to_samples(2000.0));
        assert_eq!(
            post_roll_cut(&after),
            ms_to_samples(POST_ROLL_MAX_MS as f64)
        );
        assert_eq!(post_roll_cut(&[]), 0);
    }

    #[test]
    fn flush_padding_is_noise_not_zeros_and_deterministic() {
        let mut tail = quiet(ms_to_samples(1000.0));
        let a = flush_padding(&tail, FLUSH_SAMPLES);
        let b = flush_padding(&tail, FLUSH_SAMPLES);
        assert_eq!(a.len(), FLUSH_SAMPLES);
        assert_eq!(a, b);
        assert!(a.iter().any(|x| *x != 0.0));
        assert!(a.iter().filter(|x| **x == 0.0).count() < a.len() / 100);
        let r = rms(&a);
        assert!(r > 0.0001 && r < 0.004, "pad rms {r}");
        // loud tail clamps to the same ceiling band
        tail = speech(ms_to_samples(1000.0));
        let c = flush_padding(&tail, FLUSH_SAMPLES);
        assert!(rms(&c) <= 0.0035, "loud-tail pad rms {}", rms(&c));
        assert!(c.iter().any(|x| *x != 0.0));
    }

    #[test]
    fn assemble_is_segment_then_live() {
        let pre = quiet(ms_to_samples(1000.0));
        let live = speech(ms_to_samples(100.0));
        let out = assemble(&pre, &live, 0.0);
        assert_eq!(out.len(), ms_to_samples(MIN_HOLD_MS as f64) + live.len());
        assert_eq!(&out[out.len() - live.len()..], &live[..]);
    }
}
