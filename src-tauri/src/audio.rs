//! One deterministic, non-gating speech front end for capture and raw replay.
//! Activity is an estimate for gain and diagnostics, never an admission test.
//! A detector miss must not delete a syllable. No denoiser is assumed to improve WER.
const FRAME_HZ: f64 = 100.;
const HISTORY: usize = 200;
const MIN_FLOOR: f32 = 0.00001;
const TARGET_RMS: f32 = 0.10; // -20 dBFS speech RMS target (spec ~-21 dBFS)
const MAX_GAIN: f32 = 63.10; // +36 dB: whisper can sit ~36 dB under the target level
const MIN_GAIN: f32 = 0.063;
const NOISE_CEILING: f32 = 0.008; // amplified-floor ceiling for speech boost (-42 dBFS)
const PEAK_CEILING: f32 = 0.89;
pub const HPF_HZ: f64 = 80.;
pub const CLIP_THRESHOLD: f32 = 0.99;
pub const LIMIT_CEILING: f32 = 0.891_251; // -1 dBFS
const LIMIT_LOOKAHEAD: f32 = 48.; // samples at 16 kHz = 3 ms
const LIMIT_RELEASE_TAU: f32 = 1280.; // 80 ms at 16 kHz

#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(test), expect(dead_code, reason = "Audio diagnostics are read by the benchmark harnesses"))]
pub struct Reading {
    pub active: bool,
    pub gain: f32,
    pub rms: f32,
    pub noise_rms: f32,
    pub clipped: u32,
    pub clipped_total: u64,
}

/// Cumulative level/clip accounting. `input_*` describes audio arriving at the
/// conditioner (post-ADC clipping is counted there, unrecoverable by design);
/// `output_*` describes the final conditioned 16 kHz stream.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClipStats {
    pub input_samples: u64,
    pub input_clipped: u64,
    pub input_peak: f32,
    pub output_samples: u64,
    pub output_peak: f32,
    pub limited_samples: u64,
}
impl ClipStats {
    /// A "too loud" hint is warranted once clipping is more than a stray sample.
    pub fn too_loud(&self) -> bool {
        self.input_clipped >= 16
    }
}

#[derive(Clone, Copy)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}
impl Biquad {
    fn new(rate: f64, hz: f64, q: f64, high: bool) -> Self {
        let w = 2. * std::f64::consts::PI * hz / rate;
        let c = w.cos();
        let alpha = w.sin() / (2. * q);
        let a0 = 1. + alpha;
        let b = if high {
            [(1. + c) / 2., -(1. + c), (1. + c) / 2.]
        } else {
            [(1. - c) / 2., 1. - c, (1. - c) / 2.]
        };
        Self {
            b: b.map(|v| (v / a0) as f32),
            a: [(-2. * c / a0) as f32, ((1. - alpha) / a0) as f32],
            z: [0.; 2],
        }
    }
    fn tick(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}
/// 2nd-order Butterworth high-pass, first stage of the chain (rumble/plosive-pop control).
pub struct HighPass {
    b: Biquad,
}
impl HighPass {
    pub fn new(rate: f64, hz: f64) -> Self {
        Self {
            b: Biquad::new(rate, hz, std::f64::consts::FRAC_1_SQRT_2, true),
        }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        self.b.tick(x)
    }
    #[cfg(test)]
    pub fn process(&mut self, block: &mut [f32]) {
        for x in block.iter_mut() {
            *x = self.tick(*x)
        }
    }
}
#[derive(Clone, Copy)]
struct Noise {
    history: [f32; HISTORY],
    len: usize,
    next: usize,
    floor: f32,
}
impl Default for Noise {
    fn default() -> Self {
        Self {
            history: [0.; HISTORY],
            len: 0,
            next: 0,
            floor: 0.0001,
        }
    }
}
impl Noise {
    fn observe(&mut self, x: f32, update: bool, stationary: bool) {
        self.history[self.next] = x.max(MIN_FLOOR);
        self.next = (self.next + 1) % HISTORY;
        self.len = (self.len + 1).min(HISTORY);
        if self.len < 20 || !self.next.is_multiple_of(10) {
            return;
        }
        let mut sorted = self.history;
        let pos = self.len / 10;
        let (_, q, _) = sorted[..self.len].select_nth_unstable_by(pos, |a, b| a.total_cmp(b));
        // Lower quantile includes all frames. The old speech-only freeze could
        // classify a new fan as speech forever and never learn its noise floor.
        let estimate = (*q).max(MIN_FLOOR);
        let alpha = if estimate < self.floor {
            0.35
        } else if stationary {
            0.38
        } else if update {
            0.12
        } else {
            0.012
        };
        self.floor = (self.floor + alpha * (estimate - self.floor)).clamp(MIN_FLOOR, 0.5);
    }
}
pub struct Conditioner {
    rate: f64,
    hp: HighPass,
    low: f32,
    band_alpha: f32,
    frame_len: usize,
    n: usize,
    energy: f32,
    high_energy: f32,
    previous: f32,
    previous_balance: f32,
    stationary: usize,
    wide: Noise,
    high: Noise,
    onset: usize,
    hang: usize,
    gain: f32,
    target: f32,
    attack: f32,
    release: f32,
    neutral_release: f32,
    coefficient: f32,
    input_samples: u64,
    input_clipped: u64,
    input_peak: f32,
    output_peak: f32,
}
impl Default for Conditioner {
    fn default() -> Self {
        Self::at_rate(48000.)
    }
}
impl Conditioner {
    fn at_rate(rate: f64) -> Self {
        let tau = |seconds: f64| (1. - (-1. / (rate * seconds)).exp()) as f32;
        Self {
            rate,
            hp: HighPass::new(rate, HPF_HZ),
            low: 0.,
            band_alpha: (1. - (-2. * std::f64::consts::PI * 1100. / rate).exp()) as f32,
            frame_len: (rate / FRAME_HZ).round() as usize,
            n: 0,
            energy: 0.,
            high_energy: 0.,
            previous: 0.,
            previous_balance: 0.,
            stationary: 0,
            wide: Noise::default(),
            high: Noise::default(),
            onset: 0,
            hang: 0,
            gain: 1.,
            target: 1.,
            attack: tau(0.009),
            release: tau(0.18),
            neutral_release: tau(2.0),
            coefficient: tau(0.18),
            input_samples: 0,
            input_clipped: 0,
            input_peak: 0.,
            output_peak: 0.,
        }
    }
    fn finish_frame(&mut self) {
        let rms = (self.energy / self.n as f32).sqrt();
        let high = (self.high_energy / self.n as f32).sqrt();
        let balance = high / rms.max(MIN_FLOOR);
        let stable = self.previous > MIN_FLOOR
            && (rms - self.previous).abs() <= self.previous * 0.10
            && (balance - self.previous_balance).abs() < 0.08;
        self.stationary = if stable {
            self.stationary.saturating_add(1)
        } else {
            0
        };
        let stationary = self.stationary >= 35;
        // Noise-floor-relative detection only, never absolute: +4 dB to open a
        // candidate (whisper tuning), +2 dB to hold it. No stationary veto: a
        // sustained steady vowel is speech above the floor, not background; the
        // floor itself still learns stationary sound fast via `observe` alpha.
        let margin = if self.hang > 0 { 1.28 } else { 1.58 };
        // A high-frequency excess can be unvoiced/whispered speech even without pitch.
        // It is deliberately not required to also pass a normal-voice threshold.
        let candidate = (rms > self.wide.floor * margin
            || high > self.high.floor * (margin + 0.18))
            && rms > 0.000035;
        if candidate {
            self.onset = (self.onset + 1).min(3);
            if self.onset >= 1 {
                self.hang = 40;
            }
        } else {
            self.onset = 0;
            self.hang = self.hang.saturating_sub(1);
        }
        self.wide.observe(rms, self.hang == 0, stationary);
        self.high.observe(high, self.hang == 0, stationary);
        // Gain rises only on speech-active evidence. The boost is capped so the
        // amplified noise floor never exceeds NOISE_CEILING: in a quiet room the cap
        // sits at the full +36 dB (whisper gets target level), while at low SNR the
        // cap keeps in-speech noise from being raised to speech level, which the
        // recognizer measurably prefers (see whisper harness -50 dB rows). Pauses
        // HOLD the speech gain, never recompute it from pause-frame RMS. Attenuation
        // remains for loud input only; quiet input is never pushed below unity.
        let noise_cap = (NOISE_CEILING / self.wide.floor.max(MIN_FLOOR)).clamp(1., MAX_GAIN);
        let desired = if rms > TARGET_RMS {
            (TARGET_RMS / rms).clamp(MIN_GAIN, 1.)
        } else if candidate {
            (TARGET_RMS / rms.max(MIN_FLOOR))
                .clamp(1., MAX_GAIN)
                .min(noise_cap)
        } else if self.hang > 0 && !stationary {
            self.gain.clamp(1., MAX_GAIN)
        } else {
            1.
        };
        // Fast pull-down when sound is reclassified as stationary background (the
        // floor-learning transient): without it, gain boosted during warm-up would
        // decay only slowly and keep pumping room noise between phrases.
        self.coefficient = if desired < self.gain
            && (rms > TARGET_RMS || (!candidate && self.hang == 0 && stationary))
        {
            self.attack
        }
        // Fast attack only for quiet onsets (whisper-level frames); normal-level
        // gain-ups slew at release rate so envelope/LF modulation is not pumped
        // into gain (measured: rumble regression vs quiet-preservation tradeoff,
        // threshold sits above quiet-speech phoneme peaks).
        else if candidate && desired > self.gain {
            if rms < 0.03 {
                self.attack
            } else {
                self.release
            }
        } else if !candidate && self.hang == 0 {
            self.neutral_release
        } else {
            self.release
        };
        self.target = desired;
        self.previous = rms;
        self.previous_balance = balance;
        self.n = 0;
        self.energy = 0.;
        self.high_energy = 0.;
    }
    pub fn clip_stats(&self) -> ClipStats {
        ClipStats {
            input_samples: self.input_samples,
            input_clipped: self.input_clipped,
            input_peak: self.input_peak,
            output_samples: 0,
            output_peak: self.output_peak,
            limited_samples: 0,
        }
    }
    pub fn process(&mut self, block: &mut [f32], rate: f64) -> Reading {
        if block.is_empty() || !rate.is_finite() || !(16000. ..=192000.).contains(&rate) {
            return Reading {
                active: false,
                gain: self.gain,
                rms: 0.,
                noise_rms: self.wide.floor,
                clipped: 0,
                clipped_total: self.input_clipped,
            };
        }
        if (self.rate - rate).abs() > 0.1 {
            *self = Self::at_rate(rate);
        }
        let mut power = 0.;
        let mut clipped = 0u32;
        let mut active = self.hang > 0;
        for x in block.iter_mut() {
            let raw = if x.is_finite() { x.clamp(-1., 1.) } else { 0. };
            self.input_samples = self.input_samples.saturating_add(1);
            self.input_peak = self.input_peak.max(raw.abs());
            if raw.abs() >= CLIP_THRESHOLD {
                clipped = clipped.saturating_add(1);
                self.input_clipped = self.input_clipped.saturating_add(1);
            }
            let v = self.hp.tick(raw);
            self.low += self.band_alpha * (v - self.low);
            let hi = v - self.low;
            power += v * v;
            self.energy += v * v;
            self.high_energy += hi * hi;
            self.n += 1;
            // Causal, per-sample peak protection: an abrupt shout cannot clip while
            // the next 10 ms activity frame is still being accumulated.
            self.gain += (self.target - self.gain) * self.coefficient;
            self.gain = self.gain.min(PEAK_CEILING / v.abs().max(0.000001));
            let y = (v * self.gain).clamp(-PEAK_CEILING, PEAK_CEILING);
            self.output_peak = self.output_peak.max(y.abs());
            *x = y;
            if self.n == self.frame_len {
                self.finish_frame();
                active |= self.hang > 0;
            }
        }
        Reading {
            active,
            gain: self.gain,
            rms: (power / block.len() as f32).sqrt(),
            noise_rms: self.wide.floor,
            clipped,
            clipped_total: self.input_clipped,
        }
    }
}
/// Soft lookahead limiter run at 16 kHz after resampling: the conditioner caps
/// peaks at the source rate, but antialias filtering can overshoot afterwards.
/// Gain reduction is pre-ramped toward upcoming peaks within the block (3 ms
/// lookahead) and released with an 80 ms time constant; the block is capture's
/// own framing, so live and replay derivations stay identical.
pub struct Limiter {
    gain: f32,
    env: Vec<f32>,
    input_clipped: u64,
    input_peak: f32,
    output_peak: f32,
    output_samples: u64,
    limited_samples: u64,
}
impl Default for Limiter {
    fn default() -> Self {
        Self::new()
    }
}
impl Limiter {
    pub fn new() -> Self {
        Self {
            gain: 1.,
            env: Vec::new(),
            input_clipped: 0,
            input_peak: 0.,
            output_peak: 0.,
            output_samples: 0,
            limited_samples: 0,
        }
    }
    pub fn clip_stats(&self) -> ClipStats {
        ClipStats {
            input_samples: self.output_samples,
            input_clipped: self.input_clipped,
            input_peak: self.input_peak,
            output_samples: self.output_samples,
            output_peak: self.output_peak,
            limited_samples: self.limited_samples,
        }
    }
    pub fn process(&mut self, block: &mut [f32]) {
        if block.is_empty() {
            return;
        }
        let n = block.len();
        self.env.clear();
        self.env.resize(n, 1.);
        for i in 0..n {
            let x = if block[i].is_finite() { block[i] } else { 0. };
            let a = x.abs();
            if a >= CLIP_THRESHOLD {
                self.input_clipped = self.input_clipped.saturating_add(1)
            }
            self.input_peak = self.input_peak.max(a);
            if a > LIMIT_CEILING {
                self.env[i] = (LIMIT_CEILING / a).min(1.)
            }
        }
        let attack = 1. - (-1. / LIMIT_LOOKAHEAD).exp();
        for i in (0..n.saturating_sub(1)).rev() {
            let pulled = self.env[i + 1] + (1. - self.env[i + 1]) * attack;
            if pulled < self.env[i] {
                self.env[i] = pulled
            }
        }
        let release = 1. - (-1. / LIMIT_RELEASE_TAU).exp();
        let mut cur = self.gain;
        for i in 0..n {
            let want = self.env[i];
            if want < cur {
                cur = want
            } else {
                cur += (want - cur) * release
            }
            if cur < 1. {
                self.limited_samples = self.limited_samples.saturating_add(1)
            }
            let x = if block[i].is_finite() { block[i] } else { 0. };
            let y = (x * cur).clamp(-LIMIT_CEILING, LIMIT_CEILING);
            block[i] = y;
            self.output_peak = self.output_peak.max(y.abs());
        }
        self.gain = cur;
        self.output_samples = self.output_samples.saturating_add(n as u64);
    }
}
// Continuous antialias filtering before one 16 kHz conversion. Keep phase
// across packet boundaries. Exactly the same operation is used on replay.
pub struct Resampler {
    rate: f64,
    phase: f64,
    sum: f32,
    count: u32,
    low1: Biquad,
    low2: Biquad,
}
impl Resampler {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            phase: 0.,
            sum: 0.,
            count: 0,
            low1: Biquad::new(rate, 6800., 0.5411961, false),
            low2: Biquad::new(rate, 6800., 1.306563, false),
        }
    }
    pub fn append(&mut self, source: &[f32], out: &mut Vec<f32>) {
        for &x in source {
            let x = if x.is_finite() { x } else { 0. };
            if self.rate == 16000. {
                out.push(x);
                continue;
            }
            let v = self.low2.tick(self.low1.tick(x));
            self.sum += v;
            self.count += 1;
            self.phase += 16000.;
            if self.phase >= self.rate {
                self.phase -= self.rate;
                out.push(self.sum / self.count as f32);
                self.sum = 0.;
                self.count = 0;
            }
        }
    }
}
pub struct Pipeline {
    rate: f64,
    conditioner: Conditioner,
    resampler: Resampler,
    limiter: Limiter,
    tmp: Vec<f32>,
}
impl Default for Pipeline {
    fn default() -> Self {
        Self::new(48000.)
    }
}
impl Pipeline {
    pub fn new(rate: f64) -> Self {
        Self {
            rate,
            conditioner: Conditioner::at_rate(rate),
            resampler: Resampler::new(rate),
            limiter: Limiter::new(),
            tmp: Vec::new(),
        }
    }
    pub fn clip_stats(&self) -> ClipStats {
        let mut s = self.conditioner.clip_stats();
        let l = self.limiter.clip_stats();
        s.output_samples = l.output_samples;
        s.output_peak = l.output_peak;
        s.limited_samples = l.limited_samples;
        s
    }
    pub fn process(&mut self, source: &mut [f32], rate: f64, out: &mut Vec<f32>) -> Reading {
        if (self.rate - rate).abs() > 0.1 {
            *self = Self::new(rate);
        }
        let result = self.conditioner.process(source, rate);
        self.tmp.clear();
        self.resampler.append(source, &mut self.tmp);
        self.limiter.process(&mut self.tmp);
        out.extend_from_slice(&self.tmp);
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn signal(amp: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amp * (i as f32 * 0.23).sin() * (0.75 + 0.25 * (i as f32 * 0.0017).sin()))
            .collect()
    }
    #[test]
    fn quiet_and_subthreshold_are_never_gated() {
        let mut c = Conditioner::default();
        let mut data = signal(0.000025, 480);
        c.process(&mut data, 48000.);
        assert!(data.iter().any(|x| x.abs() > 0.000001));
        let mut data = signal(0.004, 48000);
        let r = c.process(&mut data, 48000.);
        assert!(r.gain > 2.);
        assert_eq!(data.len(), 48000);
    }
    #[test]
    fn silence_stays_silent() {
        let mut c = Conditioner::default();
        let mut data = vec![0.; 48000];
        let r = c.process(&mut data, 48000.);
        assert!(!r.active);
        assert!(data.iter().all(|x| *x == 0.));
    }
    #[test]
    fn abrupt_loud_input_is_finite_and_bounded() {
        let mut c = Conditioner::default();
        c.process(&mut signal(0.001, 48000), 48000.);
        let mut data = signal(1., 480);
        data[0] = f32::NAN;
        data[1] = 1.;
        let r = c.process(&mut data, 48000.);
        assert!(r.clipped > 0);
        assert!(
            data.iter()
                .all(|x| x.is_finite() && x.abs() <= PEAK_CEILING)
        );
    }
    #[test]
    fn packet_boundaries_do_not_change_pcm() {
        let input = signal(0.004, 48000);
        let mut a = input.clone();
        let mut b = input;
        let (mut p, mut q) = (Pipeline::default(), Pipeline::default());
        let (mut x, mut y) = (vec![], vec![]);
        p.process(&mut a, 48000., &mut x);
        for part in b.chunks_mut(137) {
            q.process(part, 48000., &mut y);
        }
        assert_eq!(a, b);
        assert_eq!(x, y);
        assert_eq!(x.len(), 16000);
    }
    #[test]
    fn common_source_rates_keep_exact_sample_count() {
        for rate in [16000, 44100, 48000, 96000, 192000] {
            let mut p = Pipeline::new(rate as f64);
            let mut out = vec![];
            for part in vec![0.; rate].chunks_mut(113) {
                p.process(part, rate as f64, &mut out);
            }
            assert_eq!(out.len(), 16000);
        }
    }
    #[test]
    fn stationary_background_updates_floor_instead_of_permanent_activity() {
        let mut c = Conditioner::default();
        let mut r = Reading {
            active: false,
            gain: 1.,
            rms: 0.,
            noise_rms: 0.,
            clipped: 0,
            clipped_total: 0,
        };
        for _ in 0..400 {
            let mut data = (0..480)
                .map(|i| 0.02 * (2. * std::f32::consts::PI * 1000. * i as f32 / 48000.).sin())
                .collect::<Vec<_>>();
            r = c.process(&mut data, 48000.);
        }
        assert!(r.noise_rms > 0.004);
        assert!(!r.active);
    }
    #[test]
    fn loud_room_noise_cap_does_not_force_quiet_input_below_unity() {
        let mut c = Conditioner::default();
        c.wide.floor = 0.03;
        c.high.floor = 0.01;
        c.gain = 1.;
        c.target = 1.;
        let mut data = signal(0.005, 480);
        let r = c.process(&mut data, 48000.);
        assert!(r.gain >= 0.99);
    }
    #[test]
    fn anti_alias_filter_attenuates_out_of_band_tone() {
        let mut r = Resampler::new(48000.);
        let mut out = vec![];
        let data = (0..48000)
            .map(|i| (2. * std::f32::consts::PI * 14000. * i as f32 / 48000.).sin())
            .collect::<Vec<_>>();
        r.append(&data, &mut out);
        let power = out[100..].iter().map(|v| v * v).sum::<f32>() / (out.len() - 100) as f32;
        assert!(power < 0.01);
    }
    #[test]
    fn clip_threshold_counts_at_099_cumulatively() {
        let mut c = Conditioner::default();
        let mut data = signal(0.995, 48000);
        let r = c.process(&mut data, 48000.);
        assert!(r.clipped_total > 100, "clipped_total={}", r.clipped_total);
        assert!(c.clip_stats().too_loud());
        assert_eq!(c.clip_stats().input_clipped, r.clipped_total);
    }
    #[test]
    fn high_pass_80hz_attenuates_50hz_rumble() {
        let mut h = HighPass::new(48000., HPF_HZ);
        let mut data: Vec<f32> = (0..48000)
            .map(|i| (2. * std::f32::consts::PI * 50. * i as f32 / 48000.).sin())
            .collect();
        h.process(&mut data);
        let tail = &data[24000..];
        let power = tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32;
        assert!(power < 0.25, "50Hz power after 80Hz HPF={power}");
    }
    #[test]
    fn limiter_caps_peak_and_releases() {
        let mut l = Limiter::new();
        let mut data: Vec<f32> = (0..16000)
            .map(|i| {
                if i < 4000 {
                    (2. * std::f32::consts::PI * 200. * i as f32 / 16000.).sin()
                } else {
                    0.1 * (2. * std::f32::consts::PI * 200. * i as f32 / 16000.).sin()
                }
            })
            .collect();
        l.process(&mut data);
        assert!(
            data.iter()
                .all(|x| x.is_finite() && x.abs() <= LIMIT_CEILING + 1e-6)
        );
        assert!(data.iter().map(|x| x.abs()).fold(0f32, f32::max) > 0.8);
        assert!(l.clip_stats().limited_samples > 0);
        assert!(l.gain > 0.95, "gain after release={}", l.gain);
    }
    #[test]
    fn limiter_lookahead_ramps_gain_before_peak() {
        let mut l = Limiter::new();
        let mut data = vec![0.1f32; 16000];
        data[8000] = 1.;
        l.process(&mut data);
        assert!(
            data[7999] < 0.095,
            "pre-peak sample should already duck, got {}",
            data[7999]
        );
        assert!(data[8000] <= LIMIT_CEILING + 1e-6);
    }
    #[test]
    fn pipeline_output_peak_never_exceeds_minus_1dbfs() {
        let mut p = Pipeline::new(48000.);
        let mut out = vec![];
        let mut data = signal(1., 48000);
        for part in data.chunks_mut(1024) {
            let mut o = vec![];
            p.process(part, 48000., &mut o);
            out.extend(o);
        }
        assert_eq!(out.len(), 16000);
        assert!(
            out.iter()
                .all(|x| x.is_finite() && x.abs() <= LIMIT_CEILING + 1e-6)
        );
        assert!(p.clip_stats().output_peak <= LIMIT_CEILING + 1e-6);
    }
    #[test]
    fn pipeline_caps_resampler_overshoot_on_square_wave() {
        let mut p = Pipeline::new(48000.);
        let mut out = vec![];
        let mut data: Vec<f32> = (0..48000)
            .map(|i| if (i / 48) % 2 == 0 { 1. } else { -1. })
            .collect();
        for part in data.chunks_mut(1024) {
            let mut o = vec![];
            p.process(part, 48000., &mut o);
            out.extend(o);
        }
        assert!(
            out.iter()
                .all(|x| x.is_finite() && x.abs() <= LIMIT_CEILING + 1e-6),
            "peak={}",
            out.iter().map(|x| x.abs()).fold(0f32, f32::max)
        );
    }
    #[test]
    fn pipeline_clip_stats_count_hot_input() {
        let mut p = Pipeline::new(48000.);
        let mut out = vec![];
        let mut data = vec![0.995f32; 48000];
        for part in data.chunks_mut(1024) {
            let mut o = vec![];
            p.process(part, 48000., &mut o);
            out.extend(o);
        }
        let s = p.clip_stats();
        assert_eq!(s.input_clipped, 48000);
        assert!(s.too_loud());
        assert_eq!(s.input_samples, 48000);
    }
    // --- Problem 2 (whisper/quiet): gain lane only. ---
    fn bursts(amp: f32, seg_silence: usize, on: usize, off: usize, cycles: usize) -> Vec<f32> {
        let mut v = vec![0f32; seg_silence];
        for c in 0..cycles {
            let start = v.len();
            v.extend((0..on).map(|i| {
                amp * (2. * std::f32::consts::PI * 500. * ((start + i) as f32) / 48000.).sin()
            }));
            if c + 1 < cycles {
                v.extend(vec![0f32; off]);
            }
        }
        v
    }
    fn rms_of(xs: &[f32]) -> f32 {
        (xs.iter().map(|x| x * x).sum::<f32>() / xs.len() as f32).sqrt()
    }
    #[test]
    fn whisper_boost_reaches_36db_cap() {
        let mut c = Conditioner::default();
        let mut data = bursts(0.0028, 14400, 14400, 9600, 4);
        c.process(&mut data[..28800], 48000.);
        let r = c.process(&mut data[28800..], 48000.);
        assert!(
            r.gain > 45.,
            "quiet bursts must boost past the old +30dB/noise-ceiling caps, gain={}",
            r.gain
        );
        let tail = &data[data.len() - 4800..];
        assert!(
            rms_of(tail) > 0.05,
            "boosted bursts must approach -20dBFS target, rms={}",
            rms_of(tail)
        );
    }
    #[test]
    fn whisper_steady_vowel_stays_active() {
        let mut c = Conditioner::default();
        let mut data = bursts(0.004, 24000, 72000, 0, 1);
        let mut r = Reading {
            active: false,
            gain: 1.,
            rms: 0.,
            noise_rms: 0.,
            clipped: 0,
            clipped_total: 0,
        };
        for chunk in data.chunks_mut(4800) {
            r = c.process(chunk, 48000.);
        }
        assert!(
            r.active,
            "sustained steady quiet tone must stay speech-active (no stationary veto)"
        );
        assert!(r.gain > 8., "gain={}", r.gain);
    }
    #[test]
    fn whisper_onset_gain_is_fast() {
        let mut c = Conditioner::default();
        let mut data = bursts(0.0042, 24000, 48000, 0, 1);
        c.process(&mut data, 48000.);
        let onset = 24000;
        let first = rms_of(&data[onset..onset + 2400]);
        let steady = rms_of(&data[onset + 24000..onset + 26400]);
        assert!(steady > 0.05, "steady boosted rms={steady}");
        assert!(
            first / steady > 0.55,
            "first 50ms must already be near target gain, ratio={}",
            first / steady
        );
    }
    #[test]
    fn noise_only_does_not_pump_gain() {
        let mut c = Conditioner::default();
        let mut s: u64 = 0x12345678;
        let mut data: Vec<f32> = (0..144000)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                (((s >> 40) as f32 / 8388608.) - 1.) * 0.0035
            })
            .collect();
        let mut r = Reading {
            active: false,
            gain: 1.,
            rms: 0.,
            noise_rms: 0.,
            clipped: 0,
            clipped_total: 0,
        };
        for chunk in data.chunks_mut(4800) {
            r = c.process(chunk, 48000.);
        }
        assert!(!r.active, "steady room noise must not read as speech");
        assert!(
            r.gain < 1.6,
            "noise-only gain must stay near unity, gain={}",
            r.gain
        );
    }
    #[test]
    fn normal_level_gain_up_is_smoothed() {
        let mut c = Conditioner::default();
        let mut data = bursts(0.06, 24000, 48000, 0, 1);
        let mut r: Reading;
        r = c.process(&mut data[..24000], 48000.);
        for chunk in data[24000..24960].chunks_mut(480) {
            r = c.process(chunk, 48000.);
        }
        assert!(
            r.gain < 1.5,
            "normal-level onset must slew smoothly, not jump, gain={}",
            r.gain
        );
        let mut data2 = data[24960..].to_vec();
        for chunk in data2.chunks_mut(4800) {
            r = c.process(chunk, 48000.);
        }
        assert!(
            r.gain > 2.,
            "smoothed gain must still arrive, gain={}",
            r.gain
        );
    }
    #[test]
    fn elevated_floor_caps_speech_boost() {
        let mut c = Conditioner::default();
        let mut s: u64 = 0x87654321;
        let mut nz = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (((s >> 40) as f32 / 8388608.) - 1.) * 0.00308
        };
        let mut data: Vec<f32> = (0..48000).map(|_| nz()).collect();
        data.extend(
            (0..24000).map(|i| {
                0.02 * (2. * std::f32::consts::PI * 500. * i as f32 / 48000.).sin() + nz()
            }),
        );
        c.process(&mut data[..48000], 48000.);
        let r = c.process(&mut data[48000..], 48000.);
        assert!(
            r.gain > 2.,
            "speech over elevated floor must still boost, gain={}",
            r.gain
        );
        assert!(
            r.gain < 7.,
            "amplified-noise ceiling must cap boost at low SNR, gain={}",
            r.gain
        );
    }
}
