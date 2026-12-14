use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::model::{LoginToken, RunId};

/// Only for the login the hub gave this run. Workers refused the same token share its replacement.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RenewAgentLogin {
    pub run: RunId,
    // Older workers asked only after a refusal. An older hub replaces the token on either kind of request.
    #[serde(rename = "refused")]
    pub previous: LoginToken,
    /// A scheduled check can return the same token if it will last through another cache interval.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub can_reuse: bool,
}

impl RenewAgentLogin {
    /// How long the agent can cache the credential command's answer.
    pub const CACHE_FOR: Duration = Duration::from_mins(5);
    /// Time reserved before the first lookup, in addition to the cache interval.
    pub const LAUNCH_WINDOW: Duration = Duration::from_mins(2);
}
