/*!
 * SOURCE OF TRUTH KEYWORDS: EngineId, EngineCapabilities, LanguageSupport,
 *   EngineFeature, ModelId, ModelDescriptor, ModelState, DownloadProgress
 * WHAT:  What a transcription engine declares about itself, and what a model
 *        file is.
 * WHY:   Callers branch on declared capability, never on engine identity. This
 *        is the rule that stops the UI shipping a dead button: pin Hindi, pick
 *        an engine that has no Hindi, and Settings can say why up front instead
 *        of failing at 2am when someone actually presses the key. An engine
 *        that lies here is the only way that guarantee breaks, so
 *        realtime_factor is documented as measured rather than claimed.
 * WHERE: Returned by TranscriptionEngine::capabilities; read by the registry's
 *        engine gating and by Settings.
 */

use serde::{Deserialize, Serialize};
use specta::Type;

use super::numeric::TsNumber;

use super::transcript::LanguageCode;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub struct EngineId(pub String);

impl EngineId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub struct ModelId(pub String);

impl ModelId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ModelId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: LanguageSupport
 * WHAT:  Either every language the app knows, or an explicit set.
 * WHY:   `All` is not the same as a long list — Whisper genuinely covers 99
 *        languages and enumerating them at every call site would be noise, but
 *        Parakeet's omission of Hindi and Arabic must be a hard, checkable fact
 *        rather than a footnote.
 * WHERE: Part of EngineCapabilities; checked before a session starts.
 */
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LanguageSupport {
    All,
    Set { languages: Vec<LanguageCode> },
}

impl LanguageSupport {
    pub fn supports(&self, language: &LanguageCode) -> bool {
        match self {
            LanguageSupport::All => true,
            LanguageSupport::Set { languages } => languages.contains(language),
        }
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: EngineFeature
 * WHAT:  Optional abilities a capability entry can require of an engine.
 * WHERE: Declared per capability in registry/; matched against
 *        EngineCapabilities::features to gate UI.
 */
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EngineFeature {
    /// Can decode chunks during recording rather than only at the end.
    Streaming,
    /// Can detect the spoken language itself.
    LanguageAutoDetect,
    /// Accepts a vocabulary prompt to bias recognition — what makes the custom
    /// dictionary improve recognition rather than only patch the output.
    InitialPrompt,
    /// Runs with no network access at all.
    Offline,
    /// Can decode any supported language straight into English text.
    Translate,
}

/**
 * SOURCE OF TRUTH KEYWORDS: EngineCapabilities
 * WHAT:  One engine's self-declaration.
 * WHERE: Returned by every TranscriptionEngine implementation.
 */
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct EngineCapabilities {
    pub id: EngineId,
    pub display_name: String,
    pub languages: LanguageSupport,
    pub features: Vec<EngineFeature>,
    /// Measured on this machine, not taken from a datasheet.
    pub realtime_factor: f32,
    /// This machine transcribes too slowly for the default model to feel
    /// instant. Derived by `is_slow_hardware`; drives the model recommendation.
    pub slow_hardware: bool,
    pub requires_download: bool,
    pub runs_offline: bool,
}

impl EngineCapabilities {
    pub fn has(&self, feature: EngineFeature) -> bool {
        self.features.contains(&feature)
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: COMFORTABLE_REALTIME_FACTOR, is_slow_hardware,
 *   slow_hardware, intel_mac, recommended_model_id
 * WHAT:  Whether this machine is too slow for the default model, from its CPU
 *        architecture and the realtime factor measured at engine prepare.
 * WHY:   Below ~1.5x realtime, a dictation's words arrive noticeably after the
 *        key is released, and below 1x they fall further behind the longer
 *        someone speaks. Intel Macs always count: they decode on the CPU (Metal
 *        returns empty text there — see adapters/whisper/engine.rs), and the
 *        measured factor on an i9 MacBook Pro was 0.38–0.77. An unmeasured
 *        factor (0.0, before prepare) is NOT slow on Apple Silicon, so nothing
 *        is recommended on a guess.
 * WHERE: Filled into EngineCapabilities by the whisper engine; read by the model
 *        manager's recommendation and the default model choice.
 */
pub const COMFORTABLE_REALTIME_FACTOR: f32 = 1.5;

pub fn is_slow_hardware(realtime_factor: f32) -> bool {
    let measured = realtime_factor.is_finite() && realtime_factor > 0.0;
    cfg!(target_arch = "x86_64") || (measured && realtime_factor < COMFORTABLE_REALTIME_FACTOR)
}

/**
 * SOURCE OF TRUTH KEYWORDS: ModelDescriptor, ModelState, DownloadProgress
 * WHAT:  A downloadable model, its local status, and download progress.
 * WHY:   `sha256` is mandatory because a half-written model file passes an
 *        existence check and then fails deep inside inference, which is
 *        indistinguishable from a corrupt install. Verify by hash, never by
 *        presence.
 * WHERE: Listed by the ModelStore port; rendered by the model manager.
 */
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ModelDescriptor {
    pub id: ModelId,
    pub display_name: String,
    pub description: String,
    pub url: String,
    pub sha256: String,
    #[specta(type = TsNumber)]
    pub size_bytes: u64,
    /// Rough resident memory once loaded, so an 8GB machine can be warned.
    #[specta(type = TsNumber)]
    pub approx_ram_mb: u64,
    /// The model installed unless the user chooses otherwise, on THIS machine's
    /// architecture. See adapters/http_models/catalog.rs DEFAULT_MODEL_ID.
    pub is_default: bool,
    /// Decode work relative to the lightest model (1.0). Divides the measured
    /// realtime factor of the loaded model into every other model's expected
    /// speed. See `recommended_model_id`.
    pub relative_cost: f32,
    /// Higher is more accurate; the recommendation prefers it among the
    /// models expected to keep up.
    pub accuracy_rank: u8,
}

impl ModelDescriptor {
    /// This model's expected realtime factor, scaled from one measured on a
    /// model of `measured_cost`. None when either cost is not positive.
    fn expected_realtime_factor(&self, measured_factor: f32, measured_cost: f32) -> Option<f32> {
        (self.relative_cost > 0.0 && measured_cost > 0.0)
            .then(|| measured_factor * measured_cost / self.relative_cost)
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: recommended_model_id, is_recommended,
 *   model_recommendation, relative_cost, accuracy_rank, expected_realtime_factor
 * WHAT:  The one model to suggest on THIS machine, from the offered models, the
 *        model loaded now, its measured realtime factor and `slow_hardware`.
 * WHY:   On fast hardware, the default (Large on Apple Silicon) — unchanged.
 *        On slow hardware, the most accurate model whose expected factor —
 *        the measured one scaled by the catalog's relative costs — still
 *        reaches COMFORTABLE_REALTIME_FACTOR, so a faster Intel Mac is offered
 *        Medium instead of always Small. Without a measurement (or if nothing
 *        is expected to keep up) it is the lightest model: a guess must err
 *        toward a dictation that arrives on time. All of it reads catalog data,
 *        never model names. A suggestion only: the setting is never changed.
 * WHERE: ipc/commands/models.rs, once per list, into ModelReport::recommended;
 *        rendered as a badge and the slow-Mac notice by the model manager.
 */
pub fn recommended_model_id(
    models: &[ModelDescriptor],
    active: &ModelId,
    realtime_factor: f32,
    slow_hardware: bool,
) -> Option<ModelId> {
    if !slow_hardware {
        return models.iter().find(|m| m.is_default).map(|m| m.id.clone());
    }
    let measured = realtime_factor.is_finite() && realtime_factor > 0.0;
    let active_cost = models.iter().find(|m| m.id == *active).map(|m| m.relative_cost);
    let keeps_up = models
        .iter()
        .filter(|m| {
            measured
                && active_cost
                    .and_then(|cost| m.expected_realtime_factor(realtime_factor, cost))
                    .is_some_and(|factor| factor >= COMFORTABLE_REALTIME_FACTOR)
        })
        .max_by_key(|m| m.accuracy_rank);
    keeps_up
        .or_else(|| models.iter().min_by(|a, b| a.relative_cost.total_cmp(&b.relative_cost)))
        .map(|m| m.id.clone())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ModelState {
    NotDownloaded,
    Downloading {
        #[specta(type = TsNumber)]
        received_bytes: u64,
        #[specta(type = TsNumber)]
        total_bytes: u64,
    },
    /// Part of the file is on disk but no download is running — the app quit
    /// or the network dropped mid-download. Resumable from `received_bytes`.
    /// Distinct from Downloading, which the UI treats as busy and so offers no
    /// button: reporting a stale partial as Downloading left the user staring
    /// at a progress bar that would never move, with no way to resume.
    Interrupted {
        #[specta(type = TsNumber)]
        received_bytes: u64,
        #[specta(type = TsNumber)]
        total_bytes: u64,
    },
    /// A check of the installed file is running right now.
    Verifying,
    /// Installed, the right size, and never checked: no hash has run on this
    /// file and nothing is running one. Offered for verifying rather than
    /// reported as Verifying, which a model nobody was checking used to show
    /// forever.
    Unverified,
    /// Downloaded and hash-verified, but the Neural Engine has not compiled it
    /// yet. That compile takes 15-60s once per machine and must never happen on
    /// the hotkey path.
    Optimizing,
    Ready,
    Failed { message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct DownloadProgress {
    pub model_id: ModelId,
    #[specta(type = TsNumber)]
    pub received_bytes: u64,
    #[specta(type = TsNumber)]
    pub total_bytes: u64,
    #[specta(type = TsNumber)]
    pub bytes_per_second: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_hardware_follows_the_measured_speed_and_the_architecture() {
        assert!(is_slow_hardware(0.7), "below realtime is slow everywhere");
        assert!(
            is_slow_hardware(1.2),
            "below the comfortable factor is slow"
        );
        // Apple Silicon at 35x is fast; Intel always counts as slow.
        assert_eq!(is_slow_hardware(35.0), cfg!(target_arch = "x86_64"));
        // Unmeasured is not evidence of slowness on Apple Silicon.
        assert_eq!(is_slow_hardware(0.0), cfg!(target_arch = "x86_64"));
    }

    /// The three-model catalog's shape, named by what the rule reads.
    fn model(id: &str, is_default: bool, relative_cost: f32, accuracy_rank: u8) -> ModelDescriptor {
        ModelDescriptor {
            id: ModelId(id.into()),
            display_name: id.into(),
            description: String::new(),
            url: String::new(),
            sha256: String::new(),
            size_bytes: 1,
            approx_ram_mb: 1,
            is_default,
            relative_cost,
            accuracy_rank,
        }
    }

    fn catalog(default: &str) -> Vec<ModelDescriptor> {
        vec![
            model("large", default == "large", 4.0, 3),
            model("medium", default == "medium", 3.0, 2),
            model("small", default == "small", 1.0, 1),
        ]
    }

    fn recommend(default: &str, active: &str, factor: f32, slow: bool) -> Option<String> {
        recommended_model_id(&catalog(default), &ModelId(active.into()), factor, slow)
            .map(|id| id.0)
    }

    #[test]
    fn fast_hardware_is_recommended_the_default() {
        // Apple Silicon: Large is the default and stays the recommendation.
        assert_eq!(recommend("large", "large", 35.0, false).as_deref(), Some("large"));
        assert_eq!(recommend("large", "small", 0.0, false).as_deref(), Some("large"));
    }

    #[test]
    fn slow_hardware_is_recommended_the_most_accurate_model_that_keeps_up() {
        // Small at 5x: Medium is expected at 5/3 = 1.67x, Large at 1.25x.
        assert_eq!(recommend("small", "small", 5.0, true).as_deref(), Some("medium"));
        // Small at 7x: Large is expected at 1.75x.
        assert_eq!(recommend("small", "small", 7.0, true).as_deref(), Some("large"));
        // Large at 0.5x: only Small (2x) keeps up.
        assert_eq!(recommend("small", "large", 0.5, true).as_deref(), Some("small"));
        // Medium at 1.6x on a slow Mac keeps itself; Large would be 1.2x.
        assert_eq!(recommend("small", "medium", 1.6, true).as_deref(), Some("medium"));
    }

    #[test]
    fn slow_hardware_without_a_usable_measurement_gets_the_lightest_model() {
        // Unmeasured.
        assert_eq!(recommend("small", "small", 0.0, true).as_deref(), Some("small"));
        // Nothing keeps up, not even Small.
        assert_eq!(recommend("small", "small", 0.8, true).as_deref(), Some("small"));
        // The active model is not in the list, so its cost is unknown.
        assert_eq!(recommend("small", "gone", 9.0, true).as_deref(), Some("small"));
        assert_eq!(recommend("small", "small", f32::NAN, true).as_deref(), Some("small"));
    }

    #[test]
    fn an_empty_list_recommends_nothing() {
        assert!(recommended_model_id(&[], &ModelId("small".into()), 5.0, true).is_none());
    }
}
