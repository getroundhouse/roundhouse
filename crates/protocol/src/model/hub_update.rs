use serde::{Deserialize, Serialize};

use super::Rev;

/// How a hub installed as a service's reads of the update feed, and an update a client asked for, are going, as
/// `docs/spec/updates.md` says. The release offered is the observation `ReleaseOffered`. A hub that doesn't read the
/// feed has none. *Unconfirmed:* the shape.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HubUpdate {
    /// When the hub last read the feed, or tried to, by the hub's clock.
    pub looked_at_ms: i64,
    /// Why the last read failed, which leaves the release offered as the read before found it. `None` once a read
    /// worked.
    #[serde(default)]
    pub problem: Option<String>,
    /// `None` until a client asks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<UpdateAttempt>,
    pub rev: Rev,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UpdateAttempt {
    /// Downloading, checking and placing `to`, after which the hub restarts on it.
    #[n(1)]
    UnderWay {
        #[n(1)]
        to: String,
    },
    /// It left the hub as it was, to try again.
    #[n(2)]
    Failed {
        #[n(1)]
        to: String,
        #[n(2)]
        why: String,
    },
    /// A client shows it as none.
    #[n(3)]
    #[serde(other)]
    Unknown,
}
