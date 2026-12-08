-- SOURCE OF TRUTH KEYWORDS: message_spans, span_start, span_end, schema_v4,
--   stacked_segments, idx_conversation_messages_session
-- WHAT:  A transcript message may name a byte range of its session's final
--        text instead of all of it, and messages can be found by session.
-- WHY:   A dictation is now a stack of messages, one per spoken segment. Each
--        segment still stores NO words: it points at its slice of
--        sessions.final_text, so History stays their one owner and deleting a
--        History entry still removes every segment of it. NULL span = the
--        whole text (every row written before this migration, and backfilled
--        History). The session index serves the History backfill, which asks
--        "does this session already have a message" once per old session.
-- WHERE: Applied by db/migrations.rs when user_version < 4. Written and read by
--        services/conversation_messages.rs; resolved by conversation/thread.rs.

ALTER TABLE conversation_messages ADD COLUMN span_start INTEGER;
ALTER TABLE conversation_messages ADD COLUMN span_end INTEGER;

CREATE INDEX idx_conversation_messages_session ON conversation_messages (session_id);
