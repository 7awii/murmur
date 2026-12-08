/*!
 * SOURCE OF TRUTH KEYWORDS: conversation, ConversationFeed, observe, thread,
 *   conversation_owner, correct_message
 * WHAT:  Barrel for the conversation owner: the feed that turns the live
 *        transcript stream into conversations, and the read side that returns
 *        a thread.
 * WHY:   Its own domain module rather than part of session/, because a
 *        conversation outlives a recording — meetings and AI replies will land
 *        in the same threads, and none of them are sessions.
 * WHERE: The feed is held by ipc::context (AppState and SessionContext), fed by
 *        session/live_transcript.rs, and read by ipc/commands/conversations.rs.
 */

mod correct;
mod feed;
mod page;
mod stack;
mod thread;

#[cfg(test)]
mod correct_tests;
#[cfg(test)]
mod stack_tests;
#[cfg(test)]
mod tests;

pub use feed::ConversationFeed;
