//! An entry lasts its TTL from the start of the last request that read or wrote it, so a chat's cache expires one TTL
//! after its agent's newest request was sent. A subagent caches a conversation of its own, so only the agent's own
//! requests count.

#[cfg(test)]
mod tests;

mod state;

pub use state::{CACHE_WORTH_TELLING_TOKENS, CacheRequest, CacheState, CacheTtl, PromptCache};
