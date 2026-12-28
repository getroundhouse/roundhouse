//! The names agents call the tools by, and what a chat reads of an answer to draw it.

use serde::{Deserialize, Serialize};

use super::Refusal;
use crate::model::{ClientDevice, CommandId};

/// Each tool an agent runs commands on connected computers with, by the name it calls it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandToolName {
    Run,
    Watch,
    Stop,
}

impl CommandToolName {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Run => "run_on_computer",
            Self::Watch => "get_computer_command",
            Self::Stop => "stop_computer_command",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        [Self::Run, Self::Watch, Self::Stop].into_iter().find(|tool| tool.name() == name)
    }
}

/// What each of those tools answers with.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CommandTold {
    pub command_id: CommandId,
    pub computer: ClientDevice,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub state: ToldState,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<Refusal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stdout: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stderr: String,
    /// Only the end of the output is here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToldState {
    Starting,
    WaitingForPerson,
    Running,
    Finished,
    Stopped,
    TimedOut,
    /// It never ran, for the reason in `code` or `message`.
    DidntRun,
    #[serde(other)]
    Unknown,
}

impl ToldState {
    pub const ALL: [Self; 8] = [
        Self::Starting,
        Self::WaitingForPerson,
        Self::Running,
        Self::Finished,
        Self::Stopped,
        Self::TimedOut,
        Self::DidntRun,
        Self::Unknown,
    ];
}
