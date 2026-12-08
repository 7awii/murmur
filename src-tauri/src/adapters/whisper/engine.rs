/*!
 * SOURCE OF TRUTH KEYWORDS: WhisperEngine, WHISPER_ENGINE_ID, LoadedModel,
 *   StatePool, prepare, transcribe, capabilities, coreml_in_use, absolute_ms
 * WHAT:  The TranscriptionEngine implementation over whisper.cpp: loads the
 *        model once, measures its speed, and decodes chunks into segments.
 * WHY:   One WhisperContext for the whole process. Creating one costs ~1.5s for
 *        large-v3-turbo, so a context per transcription would put that 1.5s on
 *        the hotkey path and there would be no latency story left to tell.
 *        WhisperState is the per-inference scratch space; it is pooled and
 *        reused rather than held in a thread_local, because a thread_local
 *        cannot be scoped to an engine instance and would silently alias
 *        between two engines the moment a test or a model switch created a
 *        second one. There is exactly one ASR worker, so the pool never
 *        contends.
 * WHERE: Constructed by adapters/mod.rs::build_engine with a verified model
 *        path from the ModelStore; called only from pipeline/worker.rs on the
 *        dedicated ASR thread.
 */

use std::ffi::c_int;
use std::path::PathBuf;

use parking_lot::RwLock;
use whisper_rs::{WhisperContext, WhisperContextParameters};

use crate::error::{AppError, AppResult, ErrorAction, ErrorCode};
use crate::ports::{TranscribeRequest, TranscriptionEngine};
use crate::types::{
    AudioChunk, EngineCapabilities, EngineFeature, EngineId, LanguageCode, LanguageHint,
    LanguageSupport, TranscriptOutput, TranscriptSegment, TARGET_SAMPLE_RATE,
};

use super::benchmark::measure_realtime_factor;
use super::coreml::coreml_encoder_path;
use super::hallucination::{
    collapse_phrase_loops, is_digital_silence, is_hallucination, is_repetition_loop, rms_dbfs,
};
use super::detection::detect_language;
use super::language::all_languages;
use super::params::{build_full_params, decode_thread_count, language_code, DecodeProfile};
use super::prompt::{fit_prompt, PROMPT_TOKEN_BUDGET, TOKENIZE_CAPACITY};
use super::state_pool::StatePool;

/// The engine's stable identity. Callers must never branch on it — it exists
/// for the factory, for tracing and for the settings row.
pub const WHISPER_ENGINE_ID: &str = "whisper";

/**
 * SOURCE OF TRUTH KEYWORDS: LoadedModel
 * WHAT:  Everything that only exists after prepare() succeeded.
 * WHY:   Grouped in one struct behind one lock so "loaded" is a single
 *        observable fact. A model path plus a separate `is_ready` flag is the
 *        shape that eventually reports ready while holding no context.
 * WHERE: Held by WhisperEngine::inner.
 */
struct LoadedModel {
    /**
     * Reusable inference scratch space. See state_pool.rs for why it is a pool.
     *
     * DECLARED BEFORE `context`, and that is load-bearing: Rust drops struct
     * fields in declaration order, and every WhisperState holds Metal buffers
     * allocated from the context's device. Freeing the context first leaves
     * those states pointing at a torn-down device. Reordering these two fields
     * for tidiness reintroduces that, silently.
     */
    states: StatePool,
    context: WhisperContext,
    /// Whether this model can run whisper's translate task. See model_can_translate.
    translates: bool,
}

/**
 * SOURCE OF TRUTH KEYWORDS: WhisperEngine
 * WHAT:  The whisper.cpp engine: model path in, transcript segments out.
 * WHERE: Behind the TranscriptionEngine port; see the module WHERE.
 */
pub struct WhisperEngine {
    model_path: PathBuf,
    n_threads: c_int,
    inner: RwLock<Option<LoadedModel>>,
    /// Filled in by prepare(); realtime_factor stays 0.0 until then, which is
    /// how a caller can tell "not measured" from "measured and slow".
    measured_factor: RwLock<f32>,
}

impl WhisperEngine {
    /**
     * WHAT:  Builds the engine around a model file that has already been
     *        hash-verified by the ModelStore.
     * WHY:   Takes a path rather than a ModelId so the adapter never reaches
     *        for the network or the filesystem layout — the store owns both,
     *        and an engine that could download its own model would be a second
     *        place where a half-written file gets loaded.
     * WHERE: adapters/mod.rs::build_engine.
     */
    pub fn new(model_path: PathBuf) -> Self {
        Self {
            model_path,
            n_threads: decode_thread_count(),
            inner: RwLock::new(None),
            measured_factor: RwLock::new(0.0),
        }
    }

    pub fn model_path(&self) -> &PathBuf {
        &self.model_path
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: coreml_available, coreml_encoder_path
     * WHAT:  Whether a Core ML encoder sits where whisper.cpp will look for it.
     * WHY:   Reported, never required — whisper.cpp falls back to Metal on its
     *        own when the encoder is absent, so treating this as a precondition
     *        would turn an optional accelerator into a startup failure.
     *        It must use whisper.cpp's own path rule and not a plausible-looking
     *        one, because this value is a claim about what the engine is doing.
     *        Derived from the model path by `coreml_encoder_path`; getting that
     *        rule wrong is how an adapter reports "Core ML active" while
     *        whisper.cpp logs "failed to load" and quietly runs on Metal, which
     *        is precisely the lie EngineCapabilities exists to prevent.
     * WHERE: Traced during prepare and read by the model manager.
     */
    pub fn coreml_available(&self) -> bool {
        coreml_encoder_path(&self.model_path).is_some_and(|path| path.is_dir())
    }

    /**
     * WHAT:  Fits the prompt to whisper's own token count rather than a
     *        word-count guess that overflows on a long term.
     * WHY:   The byte-length check is not defensive tidiness — it is the only
     *        thing standing between a large dictionary and an immediate process
     *        abort. See TOKENIZE_CAPACITY in prompt.rs for what whisper-rs does
     *        with an overflowing tokenize call. A string too long to measure
     *        safely is reported as "does not fit", which is also true.
     * WHERE: Called once per transcribe, before build_full_params.
     */
    fn fit_prompt_for(&self, model: &LoadedModel, prompt: &str) -> Option<String> {
        fit_prompt(prompt, PROMPT_TOKEN_BUDGET, |text| {
            if text.len() > TOKENIZE_CAPACITY {
                return None;
            }
            model
                .context
                .tokenize(text, TOKENIZE_CAPACITY)
                .ok()
                .map(|tokens| tokens.len())
        })
    }

    /**
     * SOURCE OF TRUTH KEYWORDS: coreml_in_use
     * WHAT:  True when this build can use Core ML AND an encoder is installed
     *        where whisper.cpp will find it.
     * WHY:   Both halves are needed. The cargo feature alone says the code is
     *        compiled in; the encoder alone does nothing without it. Only when
     *        both hold does whisper.cpp route the encoder through the ANE — and
     *        that is exactly when a reduced `audio_ctx` silently produces an
     *        empty transcript. See DecodeProfile::for_chunk.
     *        Deliberately conservative: if the encoder is present but fails to
     *        load, whisper.cpp falls back to Metal and we give up the tail
     *        optimisation we could have had. Losing 240ms is a bad trade for a
     *        rare case; losing the user's sentence is not a trade at all.
     * WHERE: Read once per transcribe and logged during prepare.
     */
    fn coreml_in_use(&self) -> bool {
        cfg!(feature = "coreml") && self.coreml_available()
    }

    fn not_ready() -> AppError {
        AppError::new(
            ErrorCode::EngineNotReady,
            "The transcription model is still loading.",
        )
        .recoverable()
        .with_action(ErrorAction::Retry)
    }
}

impl TranscriptionEngine for WhisperEngine {
    fn capabilities(&self) -> EngineCapabilities {
        let mut features = vec![
            EngineFeature::Streaming,
            EngineFeature::LanguageAutoDetect,
            EngineFeature::InitialPrompt,
            EngineFeature::Offline,
        ];
        // Declared only once a loaded model has proven it can: the default
        // large-v3-turbo cannot, and offering the option would be a lie.
        if self.inner.read().as_ref().is_some_and(|model| model.translates) {
            features.push(EngineFeature::Translate);
        }
        EngineCapabilities {
            id: EngineId(WHISPER_ENGINE_ID.to_string()),
            display_name: "Whisper".to_string(),
            // Whisper genuinely covers the full set; see LanguageSupport's WHY.
            languages: LanguageSupport::All,
            features,
            // 0.0 until prepare() has measured it on this machine.
            realtime_factor: *self.measured_factor.read(),
            slow_hardware: crate::types::is_slow_hardware(*self.measured_factor.read()),
            requires_download: true,
            runs_offline: true,
        }
    }

    /**
     * WHAT:  Loads the model, creates the first state, and measures speed.
     * WHY:   Blocking and slow on purpose — this is the ~1.5s model load plus,
     *        on a machine that has never run this model, the 15-60s Core ML
     *        compile. Both are paid here, once, at startup or immediately after
     *        a download, so neither can ever surface as a hang on the hotkey.
     * WHERE: Called once by the session bootstrap; never on the hotkey path.
     */
    fn prepare(&self) -> AppResult<()> {
        if self.inner.read().is_some() {
            return Ok(());
        }

        // whisper.cpp writes its own progress and decoder trace straight to
        // stderr, and the four print_* params do not cover it. Routing its log
        // through whisper-rs's hook is the only thing that silences it, and it
        // must happen before a context exists. Idempotent by contract.
        static SILENCE_WHISPER_LOGS: std::sync::Once = std::sync::Once::new();
        SILENCE_WHISPER_LOGS.call_once(whisper_rs::install_logging_hooks);

        if !self.model_path.is_file() {
            return Err(AppError::new(
                ErrorCode::ModelMissing,
                "The transcription model has not been downloaded yet.",
            )
            .recoverable()
            .with_detail(format!("missing {}", self.model_path.display())));
        }

        let mut params = WhisperContextParameters::default();
        /*
         * SOURCE OF TRUTH KEYWORDS: use_gpu, metal_apple_silicon_only,
         *   metal_intel_empty_transcript, intel_mac_cpu_decode
         * Metal on Apple Silicon only; Intel Macs decode on the CPU. The build
         * enables Metal as a cargo feature, and asking for the GPU here is what
         * routes the encoder onto it — but on an Intel Mac (Intel UHD / AMD
         * Radeon) whisper.cpp's Metal path returns an EMPTY transcript for
         * clear speech, with no error. Measured on an i9 MacBook Pro with a
         * Radeon Pro 5500M: the same `say` sentence decoded to "" on Metal and
         * to the exact sentence on the CPU. That silent empty result is what
         * made dictation paste nothing there. Gated on the architecture rather
         * than a setting because there is no Intel configuration where the
         * Metal result is usable.
         */
        params.use_gpu(cfg!(target_arch = "aarch64"));
        // Flash attention is left off: it is mutually exclusive with DTW in
        // whisper-rs and interacts badly with a reduced audio_ctx, which is the
        // one optimisation this engine cannot give up.
        params.flash_attn(false);

        let context = WhisperContext::new_with_params(&self.model_path, params).map_err(|err| {
            AppError::new(
                ErrorCode::EngineNotReady,
                "Murmur could not load the transcription model.",
            )
            .with_action(ErrorAction::Retry)
            .with_detail(format!("{err:?} loading {}", self.model_path.display()))
        })?;

        let mut state = context.create_state().map_err(|err| {
            AppError::new(
                ErrorCode::EngineNotReady,
                "Murmur could not load the transcription model.",
            )
            .with_detail(format!("{err:?}"))
        })?;

        let measurement = measure_realtime_factor(&mut state, self.n_threads)?;

        tracing::info!(
            model = %self.model_path.display(),
            threads = self.n_threads,
            coreml_encoder_installed = self.coreml_available(),
            coreml_in_use = self.coreml_in_use(),
            realtime_factor = measurement.factor,
            probe_seconds = measurement.audio_seconds,
            elapsed_seconds = measurement.elapsed_seconds,
            "whisper engine prepared"
        );

        if self.coreml_in_use() {
            tracing::warn!(
                "Core ML encoder is live, so every chunk decodes at the full \
                 encoder context: whisper.cpp returns an empty transcript when \
                 audio_ctx is reduced with Core ML loaded. Tail latency will be \
                 several times higher than on Metal alone."
            );
        }

        *self.measured_factor.write() = measurement.factor;
        let translates = model_can_translate(
            context.is_multilingual(),
            context.model_n_audio_layer(),
            context.model_n_text_layer(),
        );
        tracing::info!(translates, "translate task support");

        *self.inner.write() = Some(LoadedModel {
            context,
            states: StatePool::seeded(state),
            translates,
        });

        Ok(())
    }

    fn is_ready(&self) -> bool {
        self.inner.read().is_some()
    }

    fn remeasure_speed(&self) -> AppResult<()> {
        let guard = self.inner.read();
        let model = guard.as_ref().ok_or_else(Self::not_ready)?;
        let mut lease = model.states.acquire(&model.context)?;
        let measurement = measure_realtime_factor(lease.get()?, self.n_threads)?;
        let mut factor = self.measured_factor.write();
        let previous = *factor;
        *factor = previous.max(measurement.factor);
        tracing::info!(
            previous,
            measured = measurement.factor,
            kept = *factor,
            "speed re-measured"
        );
        Ok(())
    }

    /**
     * WHAT:  Decodes one chunk into segments, already filtered and re-based
     *        onto the session's absolute timeline.
     * WHY:   Blocking; see the port's WHY. The order of the guards matters: the
     *        silence check runs before the model is touched at all, because the
     *        cheapest way to not hallucinate over an empty buffer is to never
     *        show it to the model.
     * WHERE: pipeline/worker.rs, on the ASR thread.
     */
    fn transcribe(
        &self,
        chunk: &AudioChunk,
        request: &TranscribeRequest,
    ) -> AppResult<Vec<TranscriptSegment>> {
        let guard = self.inner.read();
        let model = guard.as_ref().ok_or_else(Self::not_ready)?;

        // Defence 1 of docs/03 §2.4, as a backstop behind pipeline/vad.rs.
        if chunk.samples.is_empty() || is_digital_silence(&chunk.samples) {
            return Ok(Vec::new());
        }

        // A model that cannot translate ignores the request rather than
        // returning untranslated text that the rules would then treat as English.
        let output = if model.translates { request.output } else { TranscriptOutput::Original };

        let prompt = request
            .prompt
            .as_deref()
            .and_then(|prompt| self.fit_prompt_for(model, prompt));

        let mut lease = model.states.acquire(&model.context)?;
        let state = lease.get()?;

        let profile = DecodeProfile::for_chunk(
            chunk,
            self.coreml_in_use(),
            crate::types::is_slow_hardware(*self.measured_factor.read()),
        );

        // Detect here, never inside `full()`: whisper.cpp's own detection runs
        // over the previous decode's encoder context (see detection.rs). "My
        // languages" restricts the answer to the user's set, listed most-used
        // first so a close call falls to the language they usually speak.
        let candidates = match &request.language {
            LanguageHint::AutoAmong { languages } if languages.len() > 1 => Some(languages.clone()),
            LanguageHint::Auto if model.context.is_multilingual() => Some(all_languages()),
            _ => None,
        };
        let verdict = candidates.and_then(|candidates| {
            detect_language(state, &chunk.samples, profile, &candidates, self.n_threads)
        });
        if let Some(verdict) = &verdict {
            tracing::info!(
                language = %verdict.language,
                share = verdict.share,
                margin = verdict.margin,
                settled = verdict.settled,
                audio_ms = chunk.end_ms.saturating_sub(chunk.start_ms),
                "language detected"
            );
        }
        let language = verdict
            .as_ref()
            .map(|verdict| verdict.language.as_str())
            .or_else(|| language_code(&request.language));

        let params = build_full_params(
            profile,
            chunk.samples.len(),
            language,
            prompt.as_deref(),
            output.translates(),
            self.n_threads,
        );

        state.full(params, &chunk.samples).map_err(|err| {
            AppError::new(
                ErrorCode::TranscriptionFailed,
                "Murmur could not turn that recording into text.",
            )
            .recoverable()
            .with_detail(format!("{err:?}"))
        })?;

        // Whisper reports the detected language on the state, not per segment,
        // so it is resolved once for the chunk. A pinned hint
        // wins over the report: whisper answers -1 for "not detected" when the
        // language was never in question, and letting that become `None` would
        // silently downgrade the blocklist to its universal entries for the one
        // case where we know exactly which list applies.
        let detected = match language {
            Some(pinned) => Some(LanguageCode(pinned.to_string())),
            None => whisper_rs::get_lang_str(state.full_lang_id_from_state())
                .map(|code| LanguageCode(code.to_string())),
        };

        // Measured once for the chunk, not per segment: it describes the audio
        // that was decoded, and it is what qualifies the riskier blocklist
        // entries. See hallucination.rs::LIKELY_SILENCE_RMS_DBFS.
        let level_dbfs = rms_dbfs(&chunk.samples);

        // The blocklist matches TEXT, so translated output is checked against
        // the English list; `detected` stays the source language for the lock.
        let text_language = output.text_language(detected.clone());

        // Any guard firing means this decode is suspect, so its language must
        // not lock the recording — an invented "وشكرا لكم على المشاهدة" is the
        // signature of a wrong pin, not evidence for one.
        let mut rejected = false;
        let mut segments = Vec::new();
        for segment in state.as_iter() {
            // Lossy rather than strict: whisper can split a multi-byte
            // character across a segment boundary, and losing one glyph is a
            // better outcome than losing the sentence to a UTF-8 error.
            let text = match segment.to_str_lossy() {
                Ok(text) => text.trim().to_string(),
                Err(err) => {
                    tracing::warn!(?err, "unreadable whisper segment discarded");
                    continue;
                }
            };

            let no_speech = segment.no_speech_probability();
            if is_hallucination(
                &text,
                text_language.as_ref().map(LanguageCode::as_str),
                no_speech,
                level_dbfs,
            ) {
                tracing::debug!(%text, no_speech, level_dbfs, "segment dropped as hallucination");
                rejected = true;
                continue;
            }

            let text = match collapse_phrase_loops(&text) {
                Some(collapsed) => {
                    tracing::debug!(%collapsed, "collapsed a phrase repeated inside a segment");
                    rejected = true;
                    collapsed
                }
                None => text,
            };

            let previous = segments
                .last()
                .map(|kept: &TranscriptSegment| kept.text.as_str());
            if is_repetition_loop(previous, &text) {
                tracing::debug!(%text, "segment dropped as a decoder repetition loop");
                rejected = true;
                continue;
            }

            segments.push(TranscriptSegment {
                text,
                // Whisper's spans are centiseconds relative to the buffer; the
                // assembler needs them on the session's clock to de-duplicate
                // the 200ms chunk overlap.
                start_ms: absolute_ms(chunk, segment.start_timestamp()),
                end_ms: absolute_ms(chunk, segment.end_timestamp()),
                language: detected.clone(),
                language_settled: false,
            });
        }

        // A judged detection settles only when decisive; a language that was
        // given (or a model that cannot detect) keeps the old lock-on-first.
        let settled = verdict.as_ref().is_none_or(|verdict| verdict.settled) && !rejected;
        for segment in &mut segments {
            segment.language_settled = settled;
        }

        Ok(segments)
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: model_can_translate, translate_support,
 *   pruned_decoder, large_v3_turbo
 * WHAT:  Whether a model can run whisper's translate task, from its shape.
 * WHY:   large-v3-turbo and the distil models keep the 32-layer encoder but
 *        prune the decoder to 4 or 2 layers, and that fine-tune dropped the
 *        translation data: measured on turbo, Arabic with translate on came
 *        back as Arabic, while Small and Medium returned English. Every
 *        original OpenAI checkpoint has as many decoder layers as encoder
 *        layers, so a pruned decoder is the signal — read from the loaded
 *        model, never from its file name. English-only models cannot either.
 * WHERE: Computed once in prepare(); gates EngineFeature::Translate and the
 *        per-decode output in transcribe().
 */
fn model_can_translate(multilingual: bool, audio_layers: c_int, text_layers: c_int) -> bool {
    multilingual && text_layers > 0 && text_layers == audio_layers
}

/**
 * WHAT:  Converts a whisper segment timestamp into session-absolute ms.
 * WHY:   whisper.cpp reports centiseconds from the start of the buffer it was
 *        given, so the value is meaningless to the assembler until the chunk's
 *        own offset is added. Clamped to the chunk because with no_timestamps
 *        whisper reports the whole buffer and rounding must not push a segment
 *        past the chunk it came from.
 * WHERE: adapters/whisper/engine.rs only.
 */
fn absolute_ms(chunk: &AudioChunk, centiseconds: i64) -> u64 {
    let within = u64::try_from(centiseconds.max(0)).unwrap_or(0).saturating_mul(10);
    let chunk_len_ms = (chunk.samples.len() as u64 * 1000) / u64::from(TARGET_SAMPLE_RATE);
    chunk.start_ms.saturating_add(within.min(chunk_len_ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ChunkKind;

    fn silent_chunk(seconds: u64) -> AudioChunk {
        let samples = vec![0.0_f32; (TARGET_SAMPLE_RATE as u64 * seconds) as usize];
        AudioChunk {
            samples,
            start_ms: 0,
            end_ms: seconds * 1000,
            kind: ChunkKind::Tail,
            speech_ms: 0,
        }
    }

    #[test]
    fn an_unprepared_engine_refuses_rather_than_pretending() {
        let engine = WhisperEngine::new(PathBuf::from("/nonexistent/ggml-does-not-exist.bin"));
        assert!(!engine.is_ready());

        let err = engine
            .transcribe(&silent_chunk(1), &TranscribeRequest::default())
            .expect_err("an unloaded engine cannot transcribe");
        assert_eq!(err.code, ErrorCode::EngineNotReady);
        assert!(err.recoverable);
    }

    #[test]
    fn prepare_reports_a_missing_model_as_a_missing_model() {
        let engine = WhisperEngine::new(PathBuf::from("/nonexistent/ggml-does-not-exist.bin"));
        let err = engine.prepare().expect_err("there is no model there");
        assert_eq!(err.code, ErrorCode::ModelMissing);
    }

    #[test]
    fn capabilities_report_no_speed_until_it_has_been_measured() {
        let engine = WhisperEngine::new(PathBuf::from("/nonexistent/ggml-does-not-exist.bin"));
        let caps = engine.capabilities();
        assert_eq!(caps.realtime_factor, 0.0);
        assert!(caps.has(EngineFeature::InitialPrompt));
        assert!(caps.has(EngineFeature::Streaming));
        assert!(caps.has(EngineFeature::LanguageAutoDetect));
        // Unknown until a model has loaded and proven it can.
        assert!(!caps.has(EngineFeature::Translate));
        assert!(caps.has(EngineFeature::Offline));
        assert!(matches!(caps.languages, LanguageSupport::All));
    }

    #[test]
    fn only_full_decoder_multilingual_models_translate() {
        // tiny / small / medium / large-v3: decoder as deep as the encoder.
        assert!(model_can_translate(true, 4, 4));
        assert!(model_can_translate(true, 12, 12));
        assert!(model_can_translate(true, 24, 24));
        assert!(model_can_translate(true, 32, 32));
        // large-v3-turbo (4) and distil-large (2): pruned decoder.
        assert!(!model_can_translate(true, 32, 4));
        assert!(!model_can_translate(true, 32, 2));
        // English-only models have nothing to translate from.
        assert!(!model_can_translate(false, 12, 12));
    }

    #[test]
    fn a_segment_timestamp_is_rebased_and_clamped_to_its_chunk() {
        let mut chunk = silent_chunk(2);
        chunk.start_ms = 8_000;
        chunk.end_ms = 10_000;

        assert_eq!(absolute_ms(&chunk, 0), 8_000);
        assert_eq!(absolute_ms(&chunk, 50), 8_500);
        // Past the end of the buffer, and negative, are both survivable.
        assert_eq!(absolute_ms(&chunk, 9_999), 10_000);
        assert_eq!(absolute_ms(&chunk, -5), 8_000);
    }
}
