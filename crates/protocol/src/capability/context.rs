use serde::{Deserialize, Serialize};

use super::Claimed;
use super::area::area;
use crate::model::CacheTtl;

area! { "the context";
    /// How full the context is, and the most it holds, as of the agent's newest request.
    Usage => 1 usage: Claimed,
    /// The context's parts, such as the system prompt, the tools and the messages, each with its tokens.
    UsageParts => 2 usage_parts: Claimed,
    /// The agent compacts by itself as its context fills, and reports it as it starts and as it ends.
    AutoCompaction => 3 auto_compaction: Claimed,
    /// The agent compacts when asked, between turns, and names the request on the compaction. The hub sends nothing to
    /// keep to one whose [`Compaction::keeping`] says it doesn't read it.
    Compaction => 4 compaction: Compaction,
    /// A compaction reports how much of its summary it has written as it goes, since it can take minutes.
    CompactionProgress => 5 compaction_progress: Claimed,
    /// A compaction reports the summary it wrote, which is what the agent now has of the conversation before it.
    CompactionSummary => 6 compaction_summary: Claimed,
    /// A compaction reports how many tokens the context held before it, and after.
    CompactionTokens => 7 compaction_tokens: Claimed,
    /// Old calls' results are dropped from the context to make room, and each call whose result went is reported.
    Pruning => 8 pruning: Claimed,
    /// Each of the agent's requests to its model, but not a subagent's, says what the API's cache read and wrote for it,
    /// so the hub can tell when a prompt found the cache expired.
    Cache => 9 cache: Cache,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Compaction {
    #[n(1)]
    pub keeping: Keeping,
}

/// A client says it before the person types what to keep.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Keeping {
    #[n(1)]
    Read,
    /// A client doesn't ask.
    #[n(2)]
    Ignored,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Cache {
    #[n(1)]
    pub kind: CacheKind,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CacheKind {
    /// The agent marks what to cache and for how long, and each request says which of these it wrote for, so the hub
    /// knows when the cache expires.
    #[n(1)]
    Marked {
        #[n(1)]
        ttls: Vec<CacheTtl>,
    },
    /// The API caches by itself, for as long as it chooses, so the hub can't say when the cache expires.
    #[n(2)]
    Automatic,
    #[serde(other)]
    #[n(3)]
    Unknown,
}
