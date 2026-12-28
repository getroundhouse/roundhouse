use serde::{Deserialize, Serialize};

use crate::computer::Refusal;

/// What became of a command the hub took from an agent to run on a connected computer.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "how", rename_all = "snake_case")]
pub enum CommandEnd {
    #[n(1)]
    Exited {
        #[n(1)]
        status: i32,
    },
    /// While it ran.
    #[n(2)]
    Stopped,
    #[n(3)]
    TimedOut,
    /// Stopped before it started.
    #[n(4)]
    CalledOff,
    #[n(5)]
    Refused {
        #[n(1)]
        refusal: Refusal,
    },
    #[n(6)]
    LaunchFailed {
        #[n(1)]
        why: String,
    },
    /// Its computer went away before it said how the command ended.
    #[n(7)]
    Lost {
        /// Its computer had said it started. Otherwise it may have.
        #[n(1)]
        started: bool,
    },
    #[n(8)]
    #[serde(other)]
    Unknown,
}

/// What was kept of what a command printed.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Printed {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stdout: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stderr: String,
    /// The start of either was dropped.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}
