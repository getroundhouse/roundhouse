use protocol::capability::conversation::HistoryItem;
use protocol::event::{EventBody, NoticeLevel};

/// For the chat, once a resume finds its conversation missing and starts another with `history`.
pub(crate) fn conversation_missing(agent: &str, history: &[HistoryItem]) -> EventBody {
    let context = if history.is_empty() { "without its previous context" } else { "with recent chat history" };
    let message = format!("{agent} could not find the saved conversation. Starting a new one {context}.");
    EventBody::Notice { level: NoticeLevel::Warning, message, subagent: None }
}
