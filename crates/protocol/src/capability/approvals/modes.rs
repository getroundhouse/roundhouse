use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Modes {
    pub default: ApprovalMode,
    #[serde(default)]
    pub others: Vec<ApprovalMode>,
}

impl Modes {
    /// One that holds anything this build doesn't know is none, since it would match another unknown one.
    pub fn offers(&self, mode: ApprovalMode) -> bool {
        mode.is_known() && (self.default == mode || self.others.contains(&mode))
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ApprovalMode {
    pub unasked: Unasked,
    pub beyond: Beyond,
    /// `None` unless the agent's commands run in a sandbox the OS enforces, since the agent's own checks of a command
    /// can be got around.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<Sandbox>,
    /// It changes nothing until its plan is approved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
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

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Unasked {
    /// Only reads go unasked, as in Claude's `default` and Codex's `untrusted`.
    Reads,
    /// A command is beyond it.
    Edits,
    /// Everything goes unasked within its sandbox where it has one. Without a sandbox, that's full access, but for what
    /// [`AlwaysAsks`] covers.
    ///
    /// [`AlwaysAsks`]: super::Capability::AlwaysAsks
    Everything,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Beyond {
    Asks,
    /// Refused without asking, as Claude's `dontAsk` and Codex's `never` do.
    Refused,
    /// Safe uses go through silently and the person is asked before risky ones, with no verdict recorded for each.
    Classifier,
    /// A reviewer decides in the person's place, as [`ReviewVerdicts`](super::Capability::ReviewVerdicts) says.
    Reviewer,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Sandbox {
    ReadOnly,
    /// Only the worktree and the temporary directory can be written.
    Worktree,
    #[serde(other)]
    Unknown,
}
