use serde::{Deserialize, Serialize};

use super::super::ModelName;

/// A cache warns with a quarter of its time left, so a 1h cache warns with 15 minutes left.
const WARN_WITH_TTL_DIVIDED_BY: i64 = 4;
/// A cache warns with at least this left, so a 5m cache, a quarter of which is 75 seconds, still leaves time to act.
const WARN_AT_LEAST_MS: i64 = 2 * 60 * 1000;
/// A chat with less in its context than this says nothing of its cache but in its turn's card, since writing that
/// again costs little. About 15k tokens, which every chat shares, stay cached anyway.
pub const CACHE_WORTH_TELLING_TOKENS: u64 = 50_000;

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CacheTtl {
    #[n(1)]
    FiveMinutes,
    #[n(2)]
    OneHour,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

impl CacheTtl {
    pub(crate) fn warns_at_ms(self, expires: i64) -> Option<i64> {
        let warn_ms = (self.ms()? / WARN_WITH_TTL_DIVIDED_BY).max(WARN_AT_LEAST_MS);
        Some(expires.saturating_sub(warn_ms))
    }

    pub fn ms(self) -> Option<i64> {
        match self {
            CacheTtl::FiveMinutes => Some(5 * 60 * 1000),
            CacheTtl::OneHour => Some(60 * 60 * 1000),
            CacheTtl::Unknown => None,
        }
    }
}

/// The adapter says it as the model starts to answer, since by then the input has been read and written. It isn't an
/// event, since a turn makes many. The hub needs each in turn, since it finds a cache that had expired by comparing a
/// request with the one before it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CacheRequest {
    #[serde(default)]
    pub sent_ms_ago: u64,
    /// How long what it wrote lasts, or `None` when it wrote nothing, so what it read lasts as long as it did.
    #[serde(default)]
    pub ttl: Option<CacheTtl>,
    #[serde(default)]
    pub read_tokens: u64,
    #[serde(default)]
    pub written_tokens: u64,
    /// Each model has its own cache. `None` when the agent didn't say.
    #[serde(default)]
    pub model: Option<ModelName>,
    /// Whether it's the first request for a prompt, rather than the next of the same turn, or the first of a turn the
    /// agent started by itself.
    #[serde(default)]
    pub first_for_prompt: bool,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PromptCache {
    /// When the agent's newest request was sent, by the hub's clock.
    #[n(1)]
    pub used_at_ms: i64,
    #[n(2)]
    pub ttl: CacheTtl,
    #[serde(default)]
    #[n(3)]
    pub model: Option<ModelName>,
    /// What the request read from it and wrote to it.
    #[serde(default)]
    #[n(4)]
    pub tokens: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheState {
    Warm { left_ms: i64 },
    Expiring { left_ms: i64 },
    Expired { ago_ms: i64 },
}

impl PromptCache {
    pub fn expires_at_ms(&self) -> Option<i64> {
        self.ttl.ms().map(|ttl| self.used_at_ms.saturating_add(ttl))
    }

    pub fn warns_at_ms(&self) -> Option<i64> {
        self.ttl.warns_at_ms(self.expires_at_ms()?)
    }

    /// A client passes the time by its own clock, so how long is left is all it works out about the cache, and the rest
    /// it reads from the record.
    pub fn state(&self, now_ms: i64) -> Option<CacheState> {
        let (expires_at_ms, warns_at_ms) = (self.expires_at_ms()?, self.warns_at_ms()?);
        // Never more than the TTL, for a hub whose clock runs ahead of this one's.
        let left_ms = expires_at_ms.saturating_sub(now_ms).min(self.ttl.ms()?);
        Some(if left_ms <= 0 {
            CacheState::Expired { ago_ms: left_ms.saturating_neg() }
        } else if now_ms >= warns_at_ms {
            CacheState::Expiring { left_ms }
        } else {
            CacheState::Warm { left_ms }
        })
    }

    /// The share of the cache's time that's left, from 1 as it's written or read to 0 once it has expired.
    pub fn share_left(&self, now_ms: i64) -> Option<f32> {
        let ttl = self.ttl.ms()?;
        let left = self.used_at_ms.saturating_add(ttl).saturating_sub(now_ms).clamp(0, ttl);
        Some(share(left, ttl))
    }
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "a share of an hour in milliseconds, drawn as a wedge a few pixels across, which an f32 keeps"
)]
fn share(part: i64, of: i64) -> f32 {
    (part as f64 / of as f64) as f32
}
