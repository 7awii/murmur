/*!
 * SOURCE OF TRUTH KEYWORDS: conversation_tests, CapturingSink, live_then_final,
 *   cancel_marker_without_words, conversation_ordering, restart_loads_threads
 * WHAT:  Unit tests of the conversation owner: the feed driven by hand-built
 *        LiveTranscript events, against a real migrated database.
 * WHY:   Each test pins one rule from feed.rs: live decodes stack per session
 *        and no row per decode; a cancel leaves a marker with no words; lists
 *        and threads come back in a stable order; and what was persisted
 *        survives a restart while live text does not.
 * WHERE: Child of conversation/mod.rs. The actor-driven version of the same
 *        rules is session/e2e_tests/conversation.rs.
 */

use parking_lot::Mutex;

use crate::db::Database;
use crate::error::AppResult;
use crate::ports::events::EventSink;
use crate::services::conversation_messages::{self, StoredMessage};
use crate::services::{conversations, sessions};
use crate::types::{
    AudioLevel, Conversation, ConversationId, ConversationMessage, DeliveryKind, DownloadProgress,
    LanguageCode, LiveTranscript, MessageId, MessageKind, ModelId, ModelState, SessionId,
    SessionOutcome, SessionState,
};

use super::ConversationFeed;

/// Records the two conversation events; ignores the rest.
#[derive(Default)]
pub(super) struct CapturingSink {
    pub(super) conversations: Mutex<Vec<Conversation>>,
    pub(super) messages: Mutex<Vec<ConversationMessage>>,
}

impl EventSink for CapturingSink {
    fn session_state_changed(&self, _state: &SessionState) {}
    fn audio_level(&self, _level: AudioLevel) {}
    fn transcript_delivered(&self, _word_count: u32, _delivery: DeliveryKind) {}
    fn transcript_updated(&self, _transcript: &LiveTranscript) {}
    fn conversation_updated(&self, conversation: &Conversation) {
        self.conversations.lock().push(conversation.clone());
    }
    fn message_upserted(&self, message: &ConversationMessage) {
        self.messages.lock().push(message.clone());
    }
    fn set_pill_visible(&self, _visible: bool) {}
    fn download_progress(&self, _progress: DownloadProgress) {}
    fn model_state_changed(&self, _model_id: ModelId, _state: ModelState) {}
    fn engine_state_changed(&self, _state: &crate::types::EngineState) {}
    fn set_cancel_key_active(&self, _active: bool) {}
}

pub(super) fn live(session: &SessionId, text: &str) -> LiveTranscript {
    LiveTranscript {
        session_id: session.clone(),
        text: text.into(),
        latest_segment: Some(text.into()),
        language: Some(LanguageCode("en".into())),
        is_final: false,
    }
}

pub(super) fn last(session: &SessionId, text: &str) -> LiveTranscript {
    LiveTranscript {
        session_id: session.clone(),
        text: text.into(),
        latest_segment: None,
        language: if text.is_empty() { None } else { Some(LanguageCode("en".into())) },
        is_final: true,
    }
}

/// What delivery does before it publishes the final event: the History row.
pub(super) fn deliver_history_row(db: &Database, session: &SessionId, text: &str) -> AppResult<()> {
    sessions::create_session(
        db,
        &sessions::NewSession {
            id: session.clone(),
            started_at: 1,
            engine_id: "whisper".into(),
            model_id: "turbo".into(),
            app_bundle_id: None,
        },
    )?;
    sessions::finalize_session(
        db,
        session,
        &sessions::SessionResult {
            ended_at: 2,
            outcome: SessionOutcome::Delivered,
            duration_ms: 1,
            language: Some("en".into()),
            raw_text: Some(text.into()),
            final_text: Some(text.into()),
            word_count: Some(text.split_whitespace().count() as i64),
            delivery: DeliveryKind::Pasted,
            error_code: None,
            error_message: None,
        },
    )
}

/// Every stored message text, raw — to prove no words were written.
pub(super) fn stored_texts(db: &Database) -> AppResult<Vec<Option<String>>> {
    db.with_connection(|conn| {
        let mut stmt = conn.prepare("SELECT text FROM conversation_messages")?;
        let rows = stmt.query_map([], |row| row.get::<_, Option<String>>(0))?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    })
}

pub(super) fn only_conversation(db: &Database) -> AppResult<ConversationId> {
    let listed = conversations::list_conversations(db, 10)?;
    assert_eq!(listed.len(), 1, "one session must make exactly one conversation");
    Ok(listed[0].id.clone())
}

/// Was "one live message updated in place": that rewrite on every pause is
/// what the user read as their words disappearing. Each decode now stacks;
/// see stack_tests.rs for the segment rules.
#[test]
fn live_decodes_stack_then_the_final_settles_them_in_place() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let sink = CapturingSink::default();
    let feed = ConversationFeed::new();
    let session = SessionId::new();

    feed.observe(&db, &sink, &live(&session, "hello"));
    feed.observe(&db, &sink, &live(&session, "hello world"));

    let id = only_conversation(&db)?;
    assert!(
        stored_texts(&db)?.is_empty(),
        "a decode must not write a message row"
    );
    let thread = feed.thread(&db, &id)?.expect("thread");
    assert_eq!(thread.messages.len(), 2, "one live message per decode");
    assert!(thread
        .messages
        .iter()
        .all(|m| m.kind == MessageKind::TranscriptLive));
    let live_ids: Vec<MessageId> = thread.messages.iter().map(|m| m.id.clone()).collect();

    deliver_history_row(&db, &session, "hello world")?;
    feed.observe(&db, &sink, &last(&session, "hello world"));

    let thread = feed.thread(&db, &id)?.expect("thread");
    assert_eq!(
        thread.messages.len(),
        2,
        "the finals replace the live messages"
    );
    assert!(thread
        .messages
        .iter()
        .all(|m| m.kind == MessageKind::TranscriptFinal));
    let ids: Vec<MessageId> = thread.messages.iter().map(|m| m.id.clone()).collect();
    assert_eq!(
        ids, live_ids,
        "each bubble keeps its id when it becomes final"
    );
    let joined: String = thread.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(joined, "hello world", "read back from the History row");
    assert_eq!(
        stored_texts(&db)?,
        vec![None, None],
        "the words are not stored twice"
    );

    let emitted = sink.messages.lock().clone();
    assert!(
        emitted.iter().all(|m| live_ids.contains(&m.id)),
        "every upsert targets a stacked bubble"
    );
    Ok(())
}

#[test]
fn a_cancel_stores_a_marker_and_no_words() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let sink = CapturingSink::default();
    let feed = ConversationFeed::new();
    let session = SessionId::new();

    feed.observe(&db, &sink, &live(&session, "secret words"));
    // Escape: the History row is already gone and the final event is empty.
    feed.observe(&db, &sink, &last(&session, ""));

    let id = only_conversation(&db)?;
    let thread = feed.thread(&db, &id)?.expect("thread");
    assert_eq!(thread.messages.len(), 1);
    let marker = &thread.messages[0];
    assert_eq!(marker.kind, MessageKind::TranscriptCancelled);
    assert!(marker.text.is_empty(), "a cancelled marker carries no words");
    assert_eq!(marker.language, None);
    assert_eq!(stored_texts(&db)?, vec![None]);

    let emitted = sink.messages.lock().clone();
    let final_upsert = emitted.last().expect("upserts");
    assert_eq!(final_upsert.kind, MessageKind::TranscriptCancelled);
    assert!(final_upsert.text.is_empty(), "the window must drop the live words");
    Ok(())
}

#[test]
fn a_session_cancelled_before_any_decode_still_gets_its_marker() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let feed = ConversationFeed::new();
    feed.observe(&db, &CapturingSink::default(), &last(&SessionId::new(), ""));

    let id = only_conversation(&db)?;
    let thread = feed.thread(&db, &id)?.expect("thread");
    assert_eq!(thread.messages.len(), 1);
    assert_eq!(thread.messages[0].kind, MessageKind::TranscriptCancelled);
    Ok(())
}

#[test]
fn conversations_list_newest_updated_first_and_messages_oldest_first() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let sink = CapturingSink::default();
    let feed = ConversationFeed::new();
    let (first, second) = (SessionId::new(), SessionId::new());

    feed.observe(&db, &sink, &last(&first, ""));
    feed.observe(&db, &sink, &last(&second, ""));
    let listed = conversations::list_conversations(&db, 10)?;
    assert_eq!(listed.len(), 2);
    let (newer, older) = (listed[0].id.clone(), listed[1].id.clone());
    assert_eq!(
        feed.thread(&db, &newer)?.expect("thread").messages[0].session_id,
        Some(second),
        "the most recently finished session is listed first"
    );

    // Activity in the older conversation moves it back to the top.
    conversations::touch_conversation(&db, &older, i64::MAX / 2)?;
    assert_eq!(conversations::list_conversations(&db, 10)?[0].id, older);

    // Messages come back by created_at, whatever order they were written in.
    for (created_at, text) in [(300, "third"), (100, "first"), (200, "second")] {
        conversation_messages::insert_message(
            &db,
            &StoredMessage {
                id: MessageId::new(),
                conversation_id: older.clone(),
                kind: MessageKind::User,
                text: Some(text.into()),
                session_id: None,
                language: None,
                created_at,
                span: None,
            },
        )?;
    }
    let texts: Vec<String> = feed
        .thread(&db, &older)?
        .expect("thread")
        .messages
        .into_iter()
        .filter(|m| m.kind == MessageKind::User)
        .map(|m| m.text)
        .collect();
    assert_eq!(texts, vec!["first", "second", "third"]);
    Ok(())
}

#[test]
fn deleting_the_history_entry_removes_the_words_from_the_conversation() -> AppResult<()> {
    let db = Database::open_in_memory()?;
    let feed = ConversationFeed::new();
    let session = SessionId::new();
    deliver_history_row(&db, &session, "Delete me.")?;
    feed.observe(&db, &CapturingSink::default(), &last(&session, "Delete me."));
    let id = only_conversation(&db)?;

    sessions::delete_session(&db, &session)?;

    let thread = feed.thread(&db, &id)?.expect("thread");
    assert!(thread.messages.is_empty(), "History owns the words; deleting them there removes them here");
    Ok(())
}

#[test]
fn a_restart_loads_persisted_threads_and_forgets_live_text() -> AppResult<()> {
    let dir = std::env::temp_dir().join(format!("murmur-conversations-{}", SessionId::new()));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("murmur.db");
    let (finished, interrupted) = (SessionId::new(), SessionId::new());

    {
        let db = Database::open(&path)?;
        let feed = ConversationFeed::new();
        let sink = CapturingSink::default();
        deliver_history_row(&db, &finished, "Kept across restarts.")?;
        feed.observe(&db, &sink, &live(&finished, "kept across"));
        feed.observe(&db, &sink, &last(&finished, "Kept across restarts."));
        // The process dies mid-recording: this live text was never final.
        feed.observe(&db, &sink, &live(&interrupted, "never finished"));
    }

    let db = Database::open(&path)?;
    let feed = ConversationFeed::new();
    let listed = conversations::list_conversations(&db, 10)?;
    assert_eq!(listed.len(), 2, "both conversation rows were written");

    let mut threads = Vec::new();
    for conversation in &listed {
        threads.push(feed.thread(&db, &conversation.id)?.expect("thread"));
    }
    let messages: Vec<&ConversationMessage> = threads.iter().flat_map(|t| &t.messages).collect();
    assert_eq!(messages.len(), 1, "live text is never persisted: {messages:#?}");
    assert_eq!(messages[0].text, "Kept across restarts.");
    assert_eq!(messages[0].session_id, Some(finished));

    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
