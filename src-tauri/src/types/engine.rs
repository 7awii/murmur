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
 *   slow_hardware, intel_mac, recommend_small_model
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
    /// Light enough to stay responsive where `is_slow_hardware` is true.
    pub suits_slow_hardware: bool,
}

impl ModelDescriptor {
    /**
     * SOURCE OF TRUTH KEYWORDS: is_recommended, model_recommendation
     * WHAT:  Whether to suggest this model on a machine of the given speed.
     * WHY:   On slow hardware the light model, whatever the default; otherwise
     *        the default. A suggestion only: it never changes the setting, so
     *        an explicit choice of the large model on an Intel Mac stands.
     * WHERE: ModelReport, rendered as a badge by the model manager.
     */
    pub fn is_recommended(&self, slow_hardware: bool) -> bool {
        if slow_hardware {
            self.suits_slow_hardware
        } else {
            self.is_default
        }
    }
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

    fn descriptor(is_default: bool, suits_slow_hardware: bool) -> ModelDescriptor {
        ModelDescriptor {
            id: ModelId("m".into()),
            display_name: "M".into(),
            description: String::new(),
            url: String::new(),
            sha256: String::new(),
            size_bytes: 1,
            approx_ram_mb: 1,
            is_default,
            suits_slow_hardware,
        }
    }

    #[test]
    fn slow_hardware_is_recommended_the_light_model() {
        let large = descriptor(true, false);
        let small = descriptor(false, true);
        assert!(small.is_recommended(true) && !large.is_recommended(true));
        assert!(large.is_recommended(false) && !small.is_recommended(false));
    }
}
