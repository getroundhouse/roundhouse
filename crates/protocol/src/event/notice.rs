use serde::{Deserialize, Serialize};

/// The hub uses this exact message as the identity of the once-per-chat notice in stored history.
pub const SETUP_WARNING: &str = "This workspace's setup didn't finish, so the agent may find things missing.";

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NoticeLevel {
    #[n(1)]
    Info,
    #[n(2)]
    Warning,
    #[n(3)]
    Error,
    #[serde(other)]
    #[n(4)]
    Unknown,
}
