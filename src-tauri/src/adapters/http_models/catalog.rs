/*!
 * SOURCE OF TRUTH KEYWORDS: MODEL_CATALOG, catalog, descriptor_for,
 *   DEFAULT_MODEL_ID, FALLBACK_MODEL_ID, HF_BASE_URL, CatalogEntry
 * WHAT:  The static table of every model Murmur offers, with its URL, size and
 *        SHA-256.
 * WHY:   A static table rather than a fetched manifest, because listing models
 *        has to work on a plane. The whole model manager — names, sizes, RAM
 *        warnings, which one is default — is local data plus a hash check of
 *        what is on disk, so the only thing that ever needs the network is the
 *        download itself. The hashes are the upstream Git-LFS object ids read
 *        from Hugging Face's `X-Linked-Etag`; they are what makes a truncated
 *        574MB file a caught error instead of a crash inside inference.
 * WHERE: Read by adapters/http_models/store.rs; surfaced through the ModelStore
 *        port. Assets listed in docs/03-IMPLEMENTATION-NOTES.md §2.7.
 */

use crate::types::{ModelDescriptor, ModelId};

/// Every file below is resolved against this. whisper.cpp's own repository.
pub const HF_BASE_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/";

/// Full accuracy; the right model wherever decoding is fast.
pub const LARGE_MODEL_ID: &str = "large-v3-turbo-q5_0";
/// Between the two: close to Large's accuracy at roughly half its decode cost.
pub const MEDIUM_MODEL_ID: &str = "medium-q5_0";
/// A third of the size; the right model where decoding is slow.
pub const SMALL_MODEL_ID: &str = "small-q5_1";

/**
 * SOURCE OF TRUTH KEYWORDS: DEFAULT_MODEL_ID, FALLBACK_MODEL_ID,
 *   default_model_per_arch, intel_small_model
 * WHAT:  The model the app installs unless the user chooses otherwise, and the
 *        other one, per CPU architecture.
 * WHY:   Apple Silicon decodes the large model at ~35x realtime on Metal. An
 *        Intel Mac decodes on the CPU (Metal returns empty text there) at well
 *        under 1x, so the large model makes every dictation arrive late or be
 *        cut off by the finalize timeout. The small model is the honest default
 *        there. This is the ONE place the default is decided: the registry's
 *        setting default, bootstrap and the session settings all derive it.
 * WHERE: Read by registry::TRANSCRIPTION_MODEL, the catalog's `is_default`, and
 *        bootstrap's model choice.
 */
pub const DEFAULT_MODEL_ID: &str = if cfg!(target_arch = "x86_64") {
    SMALL_MODEL_ID
} else {
    LARGE_MODEL_ID
};
/// Whichever of the two is not the default on this architecture.
pub const FALLBACK_MODEL_ID: &str = if cfg!(target_arch = "x86_64") {
    LARGE_MODEL_ID
} else {
    SMALL_MODEL_ID
};

/**
 * SOURCE OF TRUTH KEYWORDS: CatalogEntry
 * WHAT:  One row of the table, in the shape a `const` can hold.
 * WHY:   ModelDescriptor owns `String`s so it can cross IPC, which no `const`
 *        can build. This is the same data with `&'static str`, converted once
 *        on read — rather than a lazily-initialised global, which would be a
 *        second source of truth with a lifetime.
 * WHERE: MODEL_CATALOG; converted by CatalogEntry::descriptor.
 */
#[derive(Debug, Clone, Copy)]
pub struct CatalogEntry {
    pub id: &'static str,
    pub display_name: &'static str,
    pub description: &'static str,
    pub file_name: &'static str,
    pub sha256: &'static str,
    pub size_bytes: u64,
    pub approx_ram_mb: u64,
    /// Decode work relative to the lightest model (1.0). See ModelDescriptor.
    pub relative_cost: f32,
    /// Higher is more accurate. See ModelDescriptor.
    pub accuracy_rank: u8,
}

impl CatalogEntry {
    pub fn descriptor(&self) -> ModelDescriptor {
        ModelDescriptor {
            id: ModelId(self.id.to_string()),
            display_name: self.display_name.to_string(),
            description: self.description.to_string(),
            url: format!("{HF_BASE_URL}{}", self.file_name),
            sha256: self.sha256.to_string(),
            size_bytes: self.size_bytes,
            approx_ram_mb: self.approx_ram_mb,
            is_default: self.id == DEFAULT_MODEL_ID,
            relative_cost: self.relative_cost,
            accuracy_rank: self.accuracy_rank,
        }
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: MODEL_CATALOG, relative_cost, accuracy_rank,
 *   medium-q5_0, model_table
 * WHAT:  The table, largest first. `is_default` is derived per architecture,
 *        not stored.
 * WHY:   `relative_cost` is what lets one measured realtime factor (of the
 *        model that is loaded) predict every other model's speed, so the
 *        recommendation never needs a model-name match. Measured, not taken
 *        from a datasheet: on an Intel i9-9880H (6 threads, CPU decode) the
 *        engine's probe read Small 4.71x and Medium 1.39x, a ratio of 3.4.
 *        Large against the 0.38-0.77x measured for it on an i9 (see
 *        is_slow_hardware) is 6.1-12.4; 8.0 leans high on purpose, because
 *        overstating a cost only ever recommends a lighter model, which
 *        arrives on time, while understating it recommends one that falls
 *        behind.
 * WHERE: Converted by CatalogEntry::descriptor; read by the store and by
 *        types::recommended_model_id through ModelDescriptor.
 */
pub const MODEL_CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        id: LARGE_MODEL_ID,
        display_name: "Large v3 Turbo",
        description: "Full accuracy across all 99 languages, quantised so it stays fast on Apple silicon.",
        file_name: "ggml-large-v3-turbo-q5_0.bin",
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        size_bytes: 574_041_195,
        approx_ram_mb: 1_100,
        relative_cost: 8.0,
        accuracy_rank: 3,
    },
    CatalogEntry {
        id: MEDIUM_MODEL_ID,
        display_name: "Medium",
        description: "Close to Large in accuracy, including accents and other languages, at about half the work. The most accurate choice for a faster Intel Mac.",
        file_name: "ggml-medium-q5_0.bin",
        sha256: "19fea4b380c3a618ec4723c3eef2eb785ffba0d0538cf43f8f235e7b3b34220f",
        size_bytes: 539_212_467,
        approx_ram_mb: 900,
        relative_cost: 3.4,
        accuracy_rank: 2,
    },
    CatalogEntry {
        id: SMALL_MODEL_ID,
        display_name: "Small",
        description: "A third of the size and memory, and fast enough for Intel Macs. Noticeably less accurate on accents and on languages other than English.",
        file_name: "ggml-small-q5_1.bin",
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        size_bytes: 190_085_487,
        approx_ram_mb: 450,
        relative_cost: 1.0,
        accuracy_rank: 1,
    },
];

/// The catalog entry with this id, if the app offers it.
pub fn descriptor_for(id: &ModelId) -> Option<&'static CatalogEntry> {
    MODEL_CATALOG.iter().find(|entry| entry.id == id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_exactly_one_default() {
        let defaults = MODEL_CATALOG
            .iter()
            .filter(|e| e.descriptor().is_default)
            .count();
        assert_eq!(defaults, 1);
        assert!(descriptor_for(&ModelId(DEFAULT_MODEL_ID.into()))
            .is_some_and(|e| e.descriptor().is_default));
    }

    #[test]
    fn the_small_model_is_offered_and_is_smaller() {
        let large = descriptor_for(&ModelId(LARGE_MODEL_ID.into())).expect("large listed");
        let small = descriptor_for(&ModelId(SMALL_MODEL_ID.into())).expect("small listed");
        assert!(small.size_bytes < large.size_bytes);
        assert!(small.approx_ram_mb < large.approx_ram_mb);
        assert!(small.relative_cost < large.relative_cost);
        assert!(small.accuracy_rank < large.accuracy_rank);
    }

    /// Medium sits strictly between the two on every axis the rule reads.
    #[test]
    fn the_medium_model_sits_between_small_and_large() {
        let large = descriptor_for(&ModelId(LARGE_MODEL_ID.into())).expect("large listed");
        let medium = descriptor_for(&ModelId(MEDIUM_MODEL_ID.into())).expect("medium listed");
        let small = descriptor_for(&ModelId(SMALL_MODEL_ID.into())).expect("small listed");
        assert!(small.relative_cost < medium.relative_cost && medium.relative_cost < large.relative_cost);
        assert!(small.accuracy_rank < medium.accuracy_rank && medium.accuracy_rank < large.accuracy_rank);
        assert!(small.size_bytes < medium.size_bytes && medium.size_bytes < large.size_bytes);
        assert!(!medium.descriptor().is_default);
    }

    /// Intel Macs decode on the CPU, so the small model is their default;
    /// Apple Silicon keeps the large one.
    #[test]
    fn the_default_follows_the_cpu_architecture() {
        let expected = if cfg!(target_arch = "x86_64") {
            SMALL_MODEL_ID
        } else {
            LARGE_MODEL_ID
        };
        assert_eq!(DEFAULT_MODEL_ID, expected);
        assert_ne!(DEFAULT_MODEL_ID, FALLBACK_MODEL_ID);
    }

    #[test]
    fn every_entry_carries_a_full_sha256_and_a_reachable_shaped_url() {
        for entry in MODEL_CATALOG {
            assert_eq!(entry.sha256.len(), 64, "{} sha256 is not 32 bytes", entry.id);
            assert!(
                entry.sha256.chars().all(|c| c.is_ascii_hexdigit()),
                "{} sha256 is not hex",
                entry.id
            );
            assert!(entry.size_bytes > 0);
            let descriptor = entry.descriptor();
            assert!(descriptor.url.starts_with(HF_BASE_URL));
            assert!(descriptor.url.ends_with(".bin"));
        }
    }

    #[test]
    fn ids_are_unique_because_they_name_files_on_disk() {
        let mut ids: Vec<&str> = MODEL_CATALOG.iter().map(|e| e.id).collect();
        ids.sort_unstable();
        let count = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), count);
    }

    #[test]
    fn an_unknown_id_is_not_invented() {
        assert!(descriptor_for(&ModelId("ggml-imaginary".into())).is_none());
    }
}
