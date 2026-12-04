use serde::{Deserialize, Serialize};

use super::Claimed;
use super::area::area;
use crate::model::CacheTtl;

area! { "the context";
    /// How full the context is, and the most it holds, as of the agent's newest request.
    Usage => usage: Claimed,
    /// The context's parts, such as the system prompt, the tools and the messages, each with its tokens.
    UsageParts => usage_parts: Claimed,
    /// The agent compacts by itself as its context fills, and reports it as it starts and as it ends.
    AutoCompaction => auto_compaction: Claimed,
    /// The agent compacts when asked, between turns, and names the request on the compaction. The hub sends nothing to
    /// keep to one whose [`Compaction::keeping`] says it doesn't read it.
    Compaction => compaction: Compaction,
    /// A compaction reports how much of its summary it has written as it goes, since it can take minutes.
    CompactionProgress => compaction_progress: Claimed,
    /// A compaction reports the summary it wrote, which is what the agent now has of the conversation before it.
    CompactionSummary => compaction_summary: Claimed,
    /// A compaction reports how many tokens the context held before it, and after.
    CompactionTokens => compaction_tokens: Claimed,
    /// Old calls' results are dropped from the context to make room, and each call whose result went is reported.
    Pruning => pruning: Claimed,
    /// Each of the agent's requests to its model, but not a subagent's, says what the API's cache read and wrote for it,
    /// so the hub can tell when a prompt found the cache expired.
    Cache => cache: Cache,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Compaction {
    pub keeping: Keeping,
}

/// A client says it before the person types what to keep.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Keeping {
    Read,
    /// A client doesn't ask.
    Ignored,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Cache {
    pub kind: CacheKind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CacheKind {
    /// The agent marks what to cache and for how long, and each request says which of these it wrote for, so the hub
    /// knows when the cache expires.
    Marked { ttls: Vec<CacheTtl> },
    /// The API caches by itself, for as long as it chooses, so the hub can't say when the cache expires.
    Automatic,
    #[serde(other)]
    Unknown,
}
