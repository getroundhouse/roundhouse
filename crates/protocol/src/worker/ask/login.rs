use std::time::Duration;

use crate::model::{LoginToken, RunId};

/// Only for the login the hub gave this run. Workers refused the same token share its replacement.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenewAgentLogin {
    #[n(1)]
    pub attempt: Option<u32>,
    #[n(2)]
    pub run: RunId,
    // Older workers asked only after a refusal. An older hub replaces the token on either kind of request.
    #[n(3)]
    pub previous: LoginToken,
    /// A scheduled check can return the same token if it will last through another cache interval.
    #[n(4)]
    pub can_reuse: bool,
}

/// The ID identifies one answer, even when the worker repeats an ask and receives the same token.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenewedLogin {
    #[n(1)]
    pub token: LoginToken,
    #[n(2)]
    pub supply: Option<u64>,
}

impl RenewAgentLogin {
    /// How long the agent can cache the credential command's answer.
    pub const CACHE_FOR: Duration = Duration::from_mins(5);
    /// Time reserved before the first lookup, in addition to the cache interval.
    pub const LAUNCH_WINDOW: Duration = Duration::from_mins(2);
}
