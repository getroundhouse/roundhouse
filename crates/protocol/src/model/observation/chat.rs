use serde::{Deserialize, Serialize};

use crate::model::{CACHE_WORTH_TELLING_TOKENS, ContextUsage, PromptCache};

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ConversationCache {
    /// `None` where the cache holds none of the conversation, as after a compaction or a change of model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub held: Option<PromptCache>,
    /// Whether the context holds at least [`CACHE_WORTH_TELLING_TOKENS`]. `false` while it isn't known.
    #[serde(default)]
    #[n(2)]
    pub worth_telling: bool,
}

impl ConversationCache {
    pub fn worked_out(held: Option<PromptCache>, context: Option<&ContextUsage>) -> Self {
        Self { held, worth_telling: context.is_some_and(|context| context.used_tokens >= CACHE_WORTH_TELLING_TOKENS) }
    }
}
