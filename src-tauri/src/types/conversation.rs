/*!
 * SOURCE OF TRUTH KEYWORDS: Conversation, ConversationId, ConversationKind,
 *   ConversationMessage, MessageId, MessageKind, ConversationThread
 * WHAT:  The vocabulary of a conversation: a thread of messages, of which a
 *        dictation is the first kind and meetings and AI replies come later.
 * WHY:   One general shape rather than a dictation-preview type, so the chat
 *        window that shows dictations live can later hold AI replies and
 *        meeting transcripts without a second model beside this one. A message
 *        names the session it came from instead of carrying a copy of what
 *        History stored — see conversation/feed.rs for the linking rule.
 *
 *        Look-ahead (not built): meeting connectors (Teams, Zoom, calendars)
 *        will create Meeting conversations. Their origin goes on as an
 *        additive `source: Option<ConversationSource>` (Local | CalendarEvent
 *        { provider, external_id }) backed by nullable columns added in a new
 *        migration, with a unique index on (provider, external_id) so a
 *        connector finds-or-creates one conversation per event. Participants
 *        go in their own table keyed by conversation_id. None of that changes
 *        a field here, so no existing row or binding breaks.
 * WHERE: Built by conversation/ (feed and thread), persisted by
 *        services/conversations.rs and services/conversation_messages.rs,
 *        pushed as ConversationUpdated / MessageUpserted, read by
 *        src/lib/use-conversations.ts.
 */

use serde::{Deserialize, Serialize};
use specta::Type;

use super::numeric::TsNumber;
use super::session::{DeliveryKind, SessionId};
use super::transcript::LanguageCode;

/// Stable identity of a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub struct ConversationId(pub String);

impl ConversationId {
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for ConversationId {
    fn default() -> Self {
        Self::new()
    }
}

/// Stable identity of a message. A live message keeps its id when it becomes
/// final, so a view replaces the bubble rather than adding a second one.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub struct MessageId(pub String);

impl MessageId {
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for MessageId {
    fn default() -> Self {
        Self::new()
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: ConversationKind, default_title
 * WHAT:  What started a conversation.
 * WHY:   Meeting is declared now, unused, so the stored column and the
 *        generated TypeScript union already have room for it.
 * WHERE: The `kind` column on conversations.
 */
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConversationKind {
    Dictation,
    Meeting,
}

impl ConversationKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ConversationKind::Dictation => "dictation",
            ConversationKind::Meeting => "meeting",
        }
    }

    /// Parses the value as stored in the database.
    pub fn from_stored(value: &str) -> Option<Self> {
        match value {
            "dictation" => Some(ConversationKind::Dictation),
            "meeting" => Some(ConversationKind::Meeting),
            _ => None,
        }
    }

    /// The title a new conversation starts with. Never derived from its words:
    /// a title built from live text would outlive an Escape that destroyed them.
    pub fn default_title(&self) -> &'static str {
        match self {
            ConversationKind::Dictation => "Dictation",
            ConversationKind::Meeting => "Meeting",
        }
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: MessageKind, TranscriptLive, TranscriptFinal,
 *   TranscriptCancelled
 * WHAT:  What a message is.
 * WHY:   TranscriptLive is never stored — it lives in memory while a session
 *        is decoding. TranscriptCancelled is a marker with NO words: the
 *        session ended without delivering (Escape, a failure, or silence), and
 *        Escape means gone. User and Ai are declared for the replies to come.
 * WHERE: The `kind` column on conversation_messages.
 */
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MessageKind {
    TranscriptLive,
    TranscriptFinal,
    TranscriptCancelled,
    User,
    Ai,
}

impl MessageKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            MessageKind::TranscriptLive => "transcript_live",
            MessageKind::TranscriptFinal => "transcript_final",
            MessageKind::TranscriptCancelled => "transcript_cancelled",
            MessageKind::User => "user",
            MessageKind::Ai => "ai",
        }
    }

    /// Parses the value as stored in the database.
    pub fn from_stored(value: &str) -> Option<Self> {
        match value {
            "transcript_live" => Some(MessageKind::TranscriptLive),
            "transcript_final" => Some(MessageKind::TranscriptFinal),
            "transcript_cancelled" => Some(MessageKind::TranscriptCancelled),
            "user" => Some(MessageKind::User),
            "ai" => Some(MessageKind::Ai),
            _ => None,
        }
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: Conversation
 * WHAT:  One thread. Timestamps are epoch milliseconds.
 * WHERE: Listed newest-updated first by list_conversations.
 */
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Conversation {
    pub id: ConversationId,
    pub kind: ConversationKind,
    pub title: String,
    #[specta(type = TsNumber)]
    pub created_at: i64,
    #[specta(type = TsNumber)]
    pub updated_at: i64,
}

/**
 * SOURCE OF TRUTH KEYWORDS: ConversationMessage
 * WHAT:  One message in a thread, as a view renders it.
 * WHY:   `text` is always the resolved text: for a final transcript it is read
 *        from the History row named by `session_id`, never stored twice.
 * WHERE: Pushed by MessageUpserted; returned inside ConversationThread.
 */
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ConversationMessage {
    pub id: MessageId,
    pub conversation_id: ConversationId,
    pub kind: MessageKind,
    pub text: String,
    pub session_id: Option<SessionId>,
    pub language: Option<LanguageCode>,
    #[specta(type = TsNumber)]
    pub created_at: i64,
    /**
     * SOURCE OF TRUTH KEYWORDS: message_delivery, message_status, Deleted
     * What became of a final transcript's words — pasted, clipboard only,
     * deleted by "delete that", a voice command. Read from the History row
     * like the words themselves, never stored on the message, so History and
     * chat cannot disagree. None for every other kind.
     */
    pub delivery: Option<DeliveryKind>,
    /**
     * SOURCE OF TRUTH KEYWORDS: target_app, paste_target_bundle
     * The bundle id of the app the dictation was spoken for — the paste
     * target chosen at its start (session/target.rs), read from the History
     * row. What a Pending message's Insert pastes into. None for other kinds.
     */
    pub target_app: Option<String>,
}

/**
 * SOURCE OF TRUTH KEYWORDS: ConversationThread
 * WHAT:  A conversation and its messages, oldest first.
 * WHERE: Returned by get_conversation.
 */
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ConversationThread {
    pub conversation: Conversation,
    pub messages: Vec<ConversationMessage>,
}

/**
 * SOURCE OF TRUTH KEYWORDS: ConversationCursor, older_page, feed_cursor
 * WHAT:  Where the next older page of the continuous feed starts: the oldest
 *        conversation already loaded.
 * WHY:   A keyset, not an offset. New dictations arrive at the newest end
 *        while the reader scrolls up; an offset would shift under them and
 *        repeat or skip a dictation. The id breaks ties between equal times.
 * WHERE: Returned inside ConversationPage; sent back by list_conversation_page.
 */
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ConversationCursor {
    #[specta(type = TsNumber)]
    pub created_at: i64,
    pub id: ConversationId,
}

/**
 * SOURCE OF TRUTH KEYWORDS: ConversationPage, continuous_feed
 * WHAT:  One page of the continuous chat: whole conversations, oldest first,
 *        and the cursor for the page before them (None when this page reaches
 *        the first dictation).
 * WHERE: Built by conversation/page.rs; returned by list_conversation_page.
 */
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ConversationPage {
    pub threads: Vec<ConversationThread>,
    pub older: Option<ConversationCursor>,
}
