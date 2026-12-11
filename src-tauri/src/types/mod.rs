/*!
 * SOURCE OF TRUTH KEYWORDS: types, AudioChunk, SessionState, TranscriptSegment,
 *   EngineCapabilities, SettingValue, LatencyStage, DictionaryEntry, LiveTranscript,
 *   Conversation, ConversationMessage, EngineState, SessionCommand, LastDelivery,
 *   HelpArticle, HelpCenter
 * WHAT:  Barrel for every shared type in the backend.
 * WHY:   One import path, and one place to look before writing a new type. The
 *        rule that types live only here is what keeps a second, subtly
 *        different Session shape from appearing beside the first.
 * WHERE: Imported across the whole crate; mirrored to TypeScript by specta so
 *        the frontend never hand-writes an IPC type.
 */

pub mod audio;
pub mod changelog;
pub mod conversation;
pub mod dictionary;
pub mod engine;
pub mod engine_state;
pub mod help;
pub mod language;
pub mod metrics;
pub mod markdown;
pub mod numeric;
pub mod overlay;
pub mod session;
pub mod settings;
pub mod transcript;
pub mod voice_command;

pub use audio::{AudioChunk, AudioLevel, CaptureMode, ChunkKind, DeviceInfo, TARGET_SAMPLE_RATE};
pub use changelog::{Changelog, ChangelogRelease, ChangelogSection};
pub use conversation::{
    Conversation, ConversationCursor, ConversationId, ConversationKind, ConversationMessage,
    ConversationPage, ConversationThread, MessageId, MessageKind,
};
pub use dictionary::{
    DictionaryEntry, DictionaryId, DictionaryWrite, DictionaryWriteOutcome, MatchKind,
};
pub use markdown::{CalloutTone, MarkdownBlock, MarkdownDoc, MarkdownInline, MarkdownLink};
pub use language::{language_label, language_options, LanguageOption, AUTO_LANGUAGE};
pub use engine::{
    is_slow_hardware, DownloadProgress, EngineCapabilities, EngineFeature, EngineId,
    LanguageSupport, ModelDescriptor, ModelId, ModelState, recommended_model_id,
    COMFORTABLE_REALTIME_FACTOR,
};
pub use engine_state::EngineState;
pub use help::{
    HelpArticle, HelpArticleInput, HelpCenter, HelpSearchInput, HelpSection, HelpSectionGroup,
};
pub use metrics::{
    ActivityDay, LanguageCount, LatencyStage, LatencySummary, MetricSample, StatsSummary,
};
pub use overlay::{
    ChatHold, ChatHoverView, OverlayAnchor, OverlayKey, OverlayMaterial, OverlayPosition,
    ScreenArea,
};
pub use session::{
    DeliveryKind, RecordingMode, SessionId, SessionOutcome, SessionState, SessionSummary,
    TextInsertion,
};
pub use settings::{
    ChoiceSource, HotkeyBinding, KeyModifier, SettingChoice, SettingKind, SettingValue,
};
pub use transcript::{
    LanguageCode, LanguageHint, LanguageVerdict, LiveTranscript, Transcript, TranscriptOutput,
    TranscriptSegment, ENGLISH_OUTPUT_LANGUAGE,
};
pub use voice_command::{
    EraseDecision, EraseRefusal, LastDelivery, SessionCommand, ERASE_WINDOW,
};
