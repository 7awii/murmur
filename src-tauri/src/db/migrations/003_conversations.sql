-- SOURCE OF TRUTH KEYWORDS: conversations, conversation_messages, schema_v3,
--   ConversationKind, MessageKind
-- WHAT:  Conversations and their messages — one conversation per dictation
--        session today, meetings and AI replies later.
-- WHY:   A final transcript message stores NO text: it names its session and
--        the words are read from sessions.final_text, which stays their one
--        owner. Deleting or purging a History entry therefore removes the words
--        from the conversation too, instead of leaving a copy behind.
--        `session_id` deliberately has no foreign key: a cancelled session's
--        row is deleted in the same step that writes its marker, and the
--        marker must outlive it.
--        Live text is never written here; it lives in memory until the final
--        event, so a decode costs no disk write.
-- WHERE: Applied by db/migrations.rs when user_version < 3. Written and read by
--        services/conversations.rs and services/conversation_messages.rs.

CREATE TABLE conversations (
    id          TEXT PRIMARY KEY,
    -- dictation | meeting
    kind        TEXT    NOT NULL,
    title       TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE INDEX idx_conversations_updated_at ON conversations (updated_at DESC);

CREATE TABLE conversation_messages (
    id              TEXT PRIMARY KEY,
    conversation_id TEXT    NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
    -- transcript_final | transcript_cancelled | user | ai
    kind            TEXT    NOT NULL,
    -- NULL for transcript messages: their words live in sessions.final_text.
    text            TEXT,
    session_id      TEXT,
    language        TEXT,
    created_at      INTEGER NOT NULL
);

CREATE INDEX idx_conversation_messages_thread
    ON conversation_messages (conversation_id, created_at);
