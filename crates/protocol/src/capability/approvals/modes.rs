use serde::{Deserialize, Serialize};

use crate::model::AgentDescription;

/// A mode an agent asks for by what it does, whatever the agent, as `start_workspace`, `start_chat` and `change_chat`
/// will take it (#3672). The hub refuses `Unknown`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModeChoice {
    FullAccess,
    Plan,
    #[serde(other)]
    Unknown,
}

impl ModeChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            ModeChoice::FullAccess => "full_access",
            ModeChoice::Plan => "plan",
            ModeChoice::Unknown => "unknown",
        }
    }

    /// Full access is the first of the agent's modes that asks about nothing, and plan is its plan mode. `None` where
    /// it has no such mode, or only one this build couldn't pass on to it.
    pub fn among(self, agent: &AgentDescription) -> Option<ApprovalMode> {
        let mode = match self {
            ModeChoice::FullAccess => agent.modes().into_iter().find(|mode| mode.is_full_access()),
            ModeChoice::Plan => agent.plan_mode(),
            ModeChoice::Unknown => None,
        };
        mode.filter(|mode| mode.is_known())
    }

    /// The choice that gives `mode` among `agent`'s modes, if one does.
    pub fn of(mode: ApprovalMode, agent: &AgentDescription) -> Option<ModeChoice> {
        [ModeChoice::FullAccess, ModeChoice::Plan].into_iter().find(|choice| choice.among(agent) == Some(mode))
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Modes {
    #[n(1)]
    pub default: ApprovalMode,
    #[serde(default)]
    #[n(2)]
    pub others: Vec<ApprovalMode>,
}

impl Modes {
    /// One that holds anything this build doesn't know is none, since it would match another unknown one.
    pub fn offers(&self, mode: ApprovalMode) -> bool {
        mode.is_known() && (self.default == mode || self.others.contains(&mode))
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ApprovalMode {
    #[n(1)]
    pub unasked: Unasked,
    #[n(2)]
    pub beyond: Beyond,
    /// `None` unless the agent's commands run in a sandbox the OS enforces, since the agent's own checks of a command
    /// can be got around.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub sandbox: Option<Sandbox>,
    /// It changes nothing until its plan is approved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[n(4)]
    pub plan: bool,
}

impl ApprovalMode {
    /// One an agent went into by itself that its adapter has no name for.
    pub const UNKNOWN: ApprovalMode =
        ApprovalMode { unasked: Unasked::Unknown, beyond: Beyond::Unknown, sandbox: None, plan: false };

    pub fn is_full_access(self) -> bool {
        self.unasked == Unasked::Everything && !self.plan
    }

    pub fn is_known(self) -> bool {
        let ApprovalMode { unasked, beyond, sandbox, plan: _ } = self;
        unasked != Unasked::Unknown && beyond != Beyond::Unknown && sandbox != Some(Sandbox::Unknown)
    }
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Unasked {
    /// Only reads go unasked, as in Claude's `default` and Codex's `untrusted`.
    #[n(1)]
    Reads,
    /// A command is beyond it.
    #[n(2)]
    Edits,
    /// Everything goes unasked within its sandbox where it has one. Without a sandbox, that's full access, but for what
    /// [`AlwaysAsks`] covers.
    ///
    /// [`AlwaysAsks`]: super::Capability::AlwaysAsks
    #[n(3)]
    Everything,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Beyond {
    #[n(1)]
    Asks,
    /// Refused without asking, as Claude's `dontAsk` and Codex's `never` do.
    #[n(2)]
    Refused,
    /// Safe uses go through silently and the person is asked before risky ones, with no verdict recorded for each.
    #[n(3)]
    Classifier,
    /// A reviewer decides in the person's place, as [`ReviewVerdicts`](super::Capability::ReviewVerdicts) says.
    #[n(4)]
    Reviewer,
    #[serde(other)]
    #[n(5)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Sandbox {
    #[n(1)]
    ReadOnly,
    /// Only the worktree and the temporary directory can be written.
    #[n(2)]
    Worktree,
    #[serde(other)]
    #[n(3)]
    Unknown,
}
