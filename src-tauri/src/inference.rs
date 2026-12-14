use crate::{
    audio_spool,
    storage::{R, err},
};
use llama_cpp_2::{
    context::params::LlamaContextParams,
    llama_backend::LlamaBackend,
    llama_batch::LlamaBatch,
    model::{LlamaModel, params::LlamaModelParams},
    sampling::LlamaSampler,
};
use sherpa_onnx::{
    OnlineRecognizer, OnlineRecognizerConfig, VadModelConfig, VoiceActivityDetector,
};
use std::{
    fs::File,
    num::NonZeroU32,
    path::Path,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};
/// Default Nemotron prompt language when no (valid) language is stored.
/// English: on the 40 hard Willow clips forced `en` cut raw disagreement
/// 104.99% -> 30.06% and script flips 25/40 -> 0/40 vs `auto` (handoff.md,
/// DEGRADED replay). Hindi speakers opt into `hi`/`hinglish`/`auto`
/// explicitly instead of silently inheriting `auto`.
pub const ASR_LANGUAGE: &str = "en";
/// User-selectable dictation language (settings key `asr_language`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AsrLanguage {
    #[default]
    English,
    Auto,
    Hindi,
    Hinglish,
}
impl AsrLanguage {
    /// Stored-setting parser: absent/unknown/legacy values fall back to
    /// English, never to the old silent `auto` default.
    pub fn parse(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("auto") => Self::Auto,
            Some("hi") | Some("hindi") => Self::Hindi,
            Some("hinglish") => Self::Hinglish,
            _ => Self::English,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Auto => "auto",
            Self::Hindi => "hi",
            Self::Hinglish => "hinglish",
        }
    }
    /// Nemotron prompt_dictionary key. Encoder metadata ids: en=0, hi=6,
    /// auto=101; there is no hinglish key (sherpa falls back to auto for
    /// unsupported languages). Latin-script Hinglish therefore uses the
    /// `en` prompt (Latin output, Hindi words romanized); speakers who
    /// want Devanagari Hindi choose `Hindi` (`hi`).
    pub fn prompt_language(&self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Auto => "auto",
            Self::Hindi => "hi",
            Self::Hinglish => "en",
        }
    }
}
#[cfg(test)]
mod language_tests {
    use super::*;
    #[test]
    fn default_language_is_english_not_auto() {
        assert_eq!(ASR_LANGUAGE, "en");
        assert_eq!(AsrLanguage::default(), AsrLanguage::English);
        assert_eq!(AsrLanguage::parse(None).prompt_language(), "en");
    }
    #[test]
    fn stored_language_parsing_is_explicit_and_safe() {
        assert_eq!(AsrLanguage::parse(Some("en")), AsrLanguage::English);
        assert_eq!(AsrLanguage::parse(Some("auto")), AsrLanguage::Auto);
        assert_eq!(AsrLanguage::parse(Some("hi")), AsrLanguage::Hindi);
        assert_eq!(AsrLanguage::parse(Some("hindi")), AsrLanguage::Hindi);
        assert_eq!(AsrLanguage::parse(Some("hinglish")), AsrLanguage::Hinglish);
        assert_eq!(AsrLanguage::parse(Some(" en ")), AsrLanguage::English);
        // Unknown/corrupt/legacy values must not silently become auto/hi.
        for bad in ["", "english", "xx", "EN", "hinglishx"] {
            assert_eq!(AsrLanguage::parse(Some(bad)), AsrLanguage::English, "{bad}");
        }
    }
    #[test]
    fn prompt_mapping_keeps_hindi_opt_in_distinct() {
        assert_eq!(AsrLanguage::English.prompt_language(), "en");
        assert_eq!(AsrLanguage::Auto.prompt_language(), "auto");
        assert_eq!(AsrLanguage::Hindi.prompt_language(), "hi");
        // No hinglish prompt id exists; Latin Hinglish must not flip to the
        // Devanagari Hindi prompt silently.
        assert_eq!(AsrLanguage::Hinglish.prompt_language(), "en");
        assert_ne!(AsrLanguage::Hinglish.prompt_language(), "hi");
        assert_eq!(AsrLanguage::Hindi.as_str(), "hi");
        assert_eq!(AsrLanguage::Hinglish.as_str(), "hinglish");
    }
}
/// S1-mini input budget per cleanup group, in S1 tokens. Long single-pass inputs
/// made greedy decoding loop until the output cap (measured on real dictation).
const GROUP_TOKENS: usize = 160;
/// Cleanup groups that kept raw ASR text because S1 failed or was rejected
/// (diagnostics; also read by the benchmark harness).
pub static S1_FALLBACK_GROUPS: AtomicUsize = AtomicUsize::new(0);
/// Typed result of one S1-mini cleanup pass over a whole dictation.
///
/// `Complete` means every cleanup group passed `normalization::inspect_s1`
/// on its whole group text. `Degraded` means at least one group failed or was
/// rejected (after split-retry); `text` is the partially cleaned join (failed
/// groups keep their own raw ASR text, never dropped) and MUST NOT be
/// auto-inserted: the session gate persists it for manual copy/recovery only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CleanupOutcome {
    Complete {
        text: String,
        total_groups: usize,
    },
    Degraded {
        text: String,
        degraded_groups: usize,
        total_groups: usize,
        reasons: Vec<String>,
    },
}
impl CleanupOutcome {
    pub fn text(&self) -> &str {
        match self {
            Self::Complete { text, .. } | Self::Degraded { text, .. } => text,
        }
    }
    pub fn is_degraded(&self) -> bool {
        matches!(self, Self::Degraded { .. })
    }
    pub fn degraded_groups(&self) -> usize {
        match self {
            Self::Complete { .. } => 0,
            Self::Degraded {
                degraded_groups, ..
            } => *degraded_groups,
        }
    }
    pub fn total_groups(&self) -> usize {
        match self {
            Self::Complete { total_groups, .. } | Self::Degraded { total_groups, .. } => {
                *total_groups
            }
        }
    }
    pub fn reasons(&self) -> &[String] {
        match self {
            Self::Complete { .. } => &[],
            Self::Degraded { reasons, .. } => reasons,
        }
    }
}
/// Assemble per-group results: no degraded group -> Complete, else Degraded.
fn assemble_outcome(
    text: String,
    degraded_groups: usize,
    total_groups: usize,
    reasons: Vec<String>,
) -> CleanupOutcome {
    if degraded_groups == 0 {
        CleanupOutcome::Complete { text, total_groups }
    } else {
        CleanupOutcome::Degraded {
            text,
            degraded_groups,
            total_groups,
            reasons,
        }
    }
}
pub struct Engine {
    asr: OnlineRecognizer,
    vad: VoiceActivityDetector,
    cleaner: CleanerWorker,
}
struct Cleaner {
    model: LlamaModel,
    backend: LlamaBackend,
}
struct CleanupJob {
    input: String,
    reply: std::sync::mpsc::SyncSender<R<CleanupOutcome>>,
}
struct CleanerWorker {
    tx: std::sync::mpsc::SyncSender<CleanupJob>,
}
impl CleanerWorker {
    fn load(root: &Path) -> R<Self> {
        let root = root.to_path_buf();
        let (tx, rx) = std::sync::mpsc::sync_channel::<CleanupJob>(1);
        let (ready, loaded) = std::sync::mpsc::sync_channel(1);
        thread::Builder::new()
            .name("superflow-s1-mini".into())
            .spawn(move || {
                let cleaner = match Cleaner::load(&root).and_then(|c| {
                    c.cleanup_group("warm up", Instant::now() + Duration::from_secs(30))?;
                    Ok(c)
                }) {
                    Ok(c) => {
                        if ready.send(Ok(())).is_err() {
                            return;
                        }
                        c
                    }
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                };
                while let Ok(job) = rx.recv() {
                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        cleaner.cleanup(&job.input)
                    })) {
                        Ok(result) => {
                            let _ = job.reply.send(result);
                        }
                        Err(_) => {
                            let _ = job.reply.send(Err(
                                "S1 worker stopped after a panic; restart required".into(),
                            ));
                            break;
                        }
                    }
                }
            })
            .map_err(err)?;
        loaded
            .recv_timeout(Duration::from_secs(120))
            .map_err(|_| "S1 worker initialization timed out".to_string())??;
        Ok(Self { tx })
    }
    fn cleanup(&self, input: &str) -> R<CleanupOutcome> {
        let (reply, rx) = std::sync::mpsc::sync_channel(1);
        self.tx
            .try_send(CleanupJob {
                input: input.to_owned(),
                reply,
            })
            .map_err(|_| "S1 worker unavailable or occupied; original retained".to_string())?;
        rx.recv_timeout(Duration::from_secs(185))
            .map_err(|_| "S1 worker did not finish; original retained".to_string())?
    }
}
impl Engine {
    pub fn load(root: &Path) -> R<Self> {
        let p = |name: &str| Some(root.join(name).to_string_lossy().into_owned());
        let mut cfg = OnlineRecognizerConfig::default();
        cfg.feat_config.sample_rate = 16000;
        cfg.feat_config.feature_dim = 80;
        cfg.model_config.transducer.encoder = p("encoder.int8.onnx");
        cfg.model_config.transducer.decoder = p("decoder.int8.onnx");
        cfg.model_config.transducer.joiner = p("joiner.int8.onnx");
        cfg.model_config.tokens = p("tokens.txt");
        cfg.model_config.num_threads = 4;
        cfg.model_config.provider = Some("cpu".into());
        cfg.enable_endpoint = false;
        cfg.decoding_method = Some("greedy_search".into());
        let asr = OnlineRecognizer::create(&cfg).ok_or("Nemotron initialization failed")?;
        // Exercise real decoder kernels before declaring readiness. Discard synthetic silence.
        {
            let warm = asr.create_stream();
            warm.accept_waveform(16000, &[0.0; 16000]);
            warm.input_finished();
            while asr.is_ready(&warm) {
                asr.decode(&warm)
            }
        }
        let mut v = VadModelConfig {
            sample_rate: 16000,
            num_threads: 1,
            provider: Some("cpu".into()),
            ..Default::default()
        };
        v.silero_vad.model = p("silero.onnx");
        v.silero_vad.threshold = 0.30;
        v.silero_vad.min_silence_duration = 0.8;
        v.silero_vad.min_speech_duration = 0.1;
        v.silero_vad.window_size = 512;
        v.silero_vad.max_speech_duration = 30.;
        let vad = VoiceActivityDetector::create(&v, 40.).ok_or("Silero initialization failed")?;
        let cleaner = CleanerWorker::load(root)?;
        Ok(Self { asr, vad, cleaner })
    }
    #[allow(dead_code, reason = "safe English-default fallback for callers that do not read the asr_language setting")]
    pub fn recognize(
        &self,
        dir: &Path,
        done: &AtomicBool,
        publication: Option<&crate::audio_publication::Reader>,
        event: impl FnMut(String, bool),
    ) -> R<(String, u64)> {
        self.recognize_with_language(AsrLanguage::English, dir, done, publication, event)
    }
    /// Production recognition under an explicit user language policy.
    /// `recognize()` remains the safe English default for callers that do
    /// not read the `asr_language` setting.
    pub fn recognize_with_language(
        &self,
        language: AsrLanguage,
        dir: &Path,
        done: &AtomicBool,
        publication: Option<&crate::audio_publication::Reader>,
        event: impl FnMut(String, bool),
    ) -> R<(String, u64)> {
        self.recognize_in(language.prompt_language(), dir, done, publication, event)
    }
    /// The production streaming loop with an explicit Nemotron prompt language
    /// (`auto`, `en`, `hi`, ... from the encoder's prompt_dictionary). Benchmarks
    /// call this directly so an A/B differs from shipping only by this string.
    pub fn recognize_in(
        &self,
        language: &str,
        dir: &Path,
        done: &AtomicBool,
        publication: Option<&crate::audio_publication::Reader>,
        mut event: impl FnMut(String, bool),
    ) -> R<(String, u64)> {
        self.vad.reset();
        let stream = self.asr.create_stream();
        stream.set_option("language", language);
        let mut consumed = 0u64;
        let mut file = None;
        let mut previous = String::new();
        let mut last_speech = false;
        let began = Instant::now();
        let mut tail: Vec<f32> = Vec::new();
        let replay = if publication.is_none() {
            Some(audio_spool::checkpoint(dir)?)
        } else {
            None
        };
        loop {
            let available = match publication {
                Some(reader) => reader.samples(),
                None => replay.ok_or("Missing recovery checkpoint")?,
            };
            if available == 0 {
                if done.load(Ordering::Acquire) {
                    return Err("No durable microphone audio".into());
                }
                if began.elapsed() > Duration::from_secs(10) {
                    return Err("No durable microphone audio".into());
                }
                if let Some(reader) = publication {
                    reader.wait()
                }
                continue;
            }
            if file.is_none() {
                file = Some(File::open(dir.join("audio.asr.f32le")).map_err(err)?)
            }
            while consumed < available {
                let n = (available - consumed).min(2560) as usize;
                let samples =
                    audio_spool::read_samples(file.as_mut().ok_or("Missing audio journal")?, n)?;
                tail.extend_from_slice(&samples);
                if tail.len() > 16000 {
                    let k = tail.len() - 16000;
                    tail.drain(..k).for_each(drop);
                }
                // VAD is metadata only, not an audio admission gate.
                self.vad.accept_waveform(&samples);
                while !self.vad.is_empty() {
                    self.vad.pop()
                }
                stream.accept_waveform(16000, &samples);
                while self.asr.is_ready(&stream) {
                    self.asr.decode(&stream)
                }
                consumed += n as u64;
                if let Some(r) = self.asr.get_result(&stream) {
                    let speech = self.vad.detected();
                    if r.text != previous || speech != last_speech {
                        previous = r.text.clone();
                        last_speech = speech;
                        event(previous.clone(), speech)
                    }
                }
            }
            if done.load(Ordering::Acquire)
                && consumed == publication.map_or(available, |reader| reader.samples())
            {
                break;
            }
            if let Some(reader) = publication {
                reader.wait()
            }
        }
        // Flush the trailing feature context, as in sherpa-onnx's streaming Nemotron example.
        // Padding is noise-floor dither estimated from this session's tail, not
        // hard digital zeros (a zero step can read as an abrupt ending).
        // Decoder-only padding is not journaled, counted or played back.
        let pad = crate::session_audio::flush_padding(&tail, crate::session_audio::FLUSH_SAMPLES);
        stream.accept_waveform(16000, &pad);
        stream.input_finished();
        while self.asr.is_ready(&stream) {
            self.asr.decode(&stream)
        }
        let text = self
            .asr
            .get_result(&stream)
            .ok_or("Nemotron returned no result")?
            .text
            .trim()
            .to_owned();
        Ok((text, consumed))
    }
    /// S1-mini cleanup with a typed outcome. Callers must not auto-insert a
    /// `Degraded` result; see `CleanupOutcome`.
    pub fn cleanup_outcome(&self, input: &str) -> R<CleanupOutcome> {
        self.cleaner.cleanup(input)
    }
}
impl Cleaner {
    fn load(root: &Path) -> R<Self> {
        let backend = LlamaBackend::init().map_err(err)?;
        let model = LlamaModel::load_from_file(
            &backend,
            root.join("s1.gguf"),
            &LlamaModelParams::default().with_n_gpu_layers(0),
        )
        .map_err(err)?;
        Ok(Self { model, backend })
    }
    fn cleanup(&self, input: &str) -> R<CleanupOutcome> {
        let deadline = Instant::now() + Duration::from_secs(180);
        let vocab = self.model.vocab();
        let parts = crate::normalization::cleanup_groups_by(input, GROUP_TOKENS, |s| {
            vocab.tokenize(s.as_bytes(), false, false).len()
        })?;
        let total_groups = parts.len();
        let mut cleaned = Vec::with_capacity(total_groups);
        let mut reasons = Vec::new();
        for (index, &part) in parts.iter().enumerate() {
            let result = if Instant::now() >= deadline {
                Err("Cleanup deadline exceeded".to_string())
            } else {
                self.clean_group(part, deadline, 0)
            };
            if let Err(reason) = &result {
                // A failed or rejected group keeps its own raw ASR text in the
                // joined text, but the outcome is Degraded so the caller never
                // auto-inserts it (previously this silently became final text).
                S1_FALLBACK_GROUPS.fetch_add(1, Ordering::Relaxed);
                eprintln!(
                    "{}",
                    serde_json::json!({"event":"s1_group_fallback","reason":reason,"bytes":part.len()})
                );
                reasons.push(format!("group {}: {reason}", index + 1));
            }
            cleaned.push(crate::normalization::group_text(part, result));
        }
        let degraded_groups = reasons.len();
        Ok(assemble_outcome(
            crate::normalization::join_groups(&cleaned),
            degraded_groups,
            total_groups,
            reasons,
        ))
    }
    /// Clean one group; on failure/rejection, retry it split in half (same
    /// prompt and guard, shorter generation) up to depth 2. The joined split
    /// result must pass `inspect_s1` on the whole original group, so a split
    /// retry can never weaken the guard applied to the unsplit group.
    fn clean_group(&self, part: &str, deadline: Instant, depth: usize) -> R<String> {
        let attempt = self
            .cleanup_group(part, deadline)
            .and_then(|text| crate::normalization::inspect_s1(part, &text));
        if attempt.is_ok() || depth >= 2 || Instant::now() + Duration::from_secs(10) >= deadline {
            return attempt;
        }
        let first_reason = attempt.expect_err("checked is_err above");
        let budget = (GROUP_TOKENS >> depth).max(1);
        let vocab = self.model.vocab();
        let subs = crate::normalization::cleanup_groups_by(part, budget, |s| {
            vocab.tokenize(s.as_bytes(), false, false).len()
        })?;
        if subs.len() < 2 {
            return Err(first_reason);
        }
        let mut texts = Vec::with_capacity(subs.len());
        for sub in subs {
            match self.clean_group(sub, deadline, depth + 1) {
                Ok(text) => texts.push(text),
                Err(reason) => {
                    return Err(format!("{first_reason}; split retry: {reason}"));
                }
            }
        }
        crate::normalization::inspect_s1(part, &crate::normalization::join_groups(&texts))
            .map_err(|reason| format!("{first_reason}; split retry: {reason}"))
    }
    fn cleanup_group(&self, input: &str, deadline: Instant) -> R<String> {
        let prompt = format!(
            "<|im_start|>system\nYou are a text normalizer for speech-to-text transcripts. The input begins with a control line specifying the styling, structure, and context settings; clean the transcript to match those settings and output only the cleaned text.<|im_end|>\n<|im_start|>user\n[Styling: semi-formal] [Structure: prose] [Context: general]\n{input}<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n"
        );
        if input.contains("<|im_") || input.contains("<think>") {
            return Err("Transcript contains reserved model control tokens".into());
        }
        let vocab = self.model.vocab();
        let tokens = vocab.tokenize(prompt.as_bytes(), false, true);
        if tokens.is_empty() || tokens.len() > 768 {
            return Err("Dictation exceeds current cleanup context; raw text retained".into());
        }
        // Bounded-input check before paying for the prompt decode below.
        let input_tokens = vocab.tokenize(input.as_bytes(), false, false).len();
        if input_tokens > 590 {
            return Err("S1-mini input exceeds bounded token budget; original retained".into());
        }
        let mut ctx = self
            .model
            .new_context(
                &self.backend,
                LlamaContextParams::default()
                    .with_n_ctx(NonZeroU32::new(2048))
                    .with_n_batch(768)
                    .with_n_ubatch(256)
                    .with_offload_kqv(false)
                    .with_op_offload(false)
                    .with_n_threads(4)
                    .with_n_threads_batch(4),
            )
            .map_err(err)?;
        let mut batch = LlamaBatch::new(768, 1);
        for (i, t) in tokens.iter().enumerate() {
            batch
                .add(*t, i as i32, &[0], i + 1 == tokens.len())
                .map_err(err)?
        }
        ctx.decode(&mut batch).map_err(err)?;
        // Bare greedy decoding loops degenerately on long dictation (measured
        // dup-4gram 0.65-0.99, output-cap exhaustion); a mild repeat penalty over
        // the last 64 tokens breaks loops while staying deterministic. The output
        // cap stays: inspect_s1's repetition guard is the second line of defence.
        let mut sampler = LlamaSampler::chain_simple([
            LlamaSampler::penalties(self.model.n_vocab(), 64, 1.08, 0.0, 0.0),
            LlamaSampler::greedy(),
        ]);
        let mut bytes = Vec::new();
        let start = Instant::now();
        const MAX_OUTPUT_TOKENS: usize = 800;
        let limit = (2048 - tokens.len())
            .min(MAX_OUTPUT_TOKENS)
            .min((input_tokens * 13).div_ceil(10) + 32);
        for i in 0..limit {
            if start.elapsed() > Duration::from_secs(90) || Instant::now() >= deadline {
                return Err("S1 cleanup deadline exceeded".into());
            }
            let t = sampler.sample(&ctx, batch.n_tokens() - 1);
            sampler.accept(t);
            if vocab.is_eog(t) {
                return String::from_utf8(bytes).map_err(err);
            }
            bytes.extend(vocab.token_to_piece(t, false, None));
            batch.clear();
            batch
                .add(t, (tokens.len() + i) as i32, &[0], true)
                .map_err(err)?;
            ctx.decode(&mut batch).map_err(err)?;
        }
        Err("S1 output reached the token limit; raw text retained".into())
    }
}

#[cfg(test)]
mod cleanup_outcome_tests {
    use super::*;

    #[test]
    fn assemble_complete_when_no_group_degraded() {
        let outcome = assemble_outcome("Cleaned text.".into(), 0, 3, Vec::new());
        assert!(!outcome.is_degraded());
        assert_eq!(outcome.text(), "Cleaned text.");
        assert_eq!(outcome.degraded_groups(), 0);
        assert_eq!(outcome.total_groups(), 3);
        assert!(outcome.reasons().is_empty());
    }

    #[test]
    fn assemble_degraded_carries_counts_reasons_and_partial_text() {
        let outcome = assemble_outcome(
            "Cleaned part. raw fallback part".into(),
            1,
            2,
            vec!["group 2: S1-mini changed a spoken number".into()],
        );
        assert!(outcome.is_degraded());
        assert_eq!(outcome.text(), "Cleaned part. raw fallback part");
        assert_eq!(outcome.degraded_groups(), 1);
        assert_eq!(outcome.total_groups(), 2);
        assert_eq!(outcome.reasons().len(), 1);
        assert!(outcome.reasons()[0].contains("group 2"));
    }

    #[test]
    fn filler_empty_is_complete_not_degraded() {
        // inspect_s1 accepts empty output for filler-only groups; that group
        // counted as cleaned must not degrade the whole dictation.
        let outcome = assemble_outcome(String::new(), 0, 1, Vec::new());
        assert!(!outcome.is_degraded());
        assert!(outcome.text().is_empty());
    }
}
