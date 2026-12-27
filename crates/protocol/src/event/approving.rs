use serde::{Deserialize, Serialize};

use super::EventBody;
use crate::capability::approvals::Request;
use crate::model::{ApprovalId, CommandId, ToolUseId};

/// What an approval decides. Whoever records one has to say, since nothing later can work it out.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(from = "Named", into = "Named")]
pub enum About {
    /// Its result then says whether the person denied it.
    Call(ToolUseId),
    Command(CommandId),
    /// Nothing else in the chat stands for it, as with a plan, or the agent's CLI didn't say which call it's about.
    Itself,
}

#[derive(Serialize, Deserialize)]
struct Named {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool_use_id: Option<ToolUseId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    command_id: Option<CommandId>,
}

impl From<Named> for About {
    fn from(named: Named) -> Self {
        match named {
            Named { command_id: Some(id), .. } => Self::Command(id),
            Named { tool_use_id, .. } => Self::call(tool_use_id),
        }
    }
}

impl From<About> for Named {
    fn from(about: About) -> Self {
        let (tool_use_id, command_id) = match about {
            About::Call(id) => (Some(id), None),
            About::Command(id) => (None, Some(id)),
            About::Itself => (None, None),
        };
        Self { tool_use_id, command_id }
    }
}

impl About {
    /// The call an agent's CLI asks to make, by the ID it gives, if it gives one.
    pub fn call(id: Option<ToolUseId>) -> Self {
        id.map_or(Self::Itself, Self::Call)
    }

    pub fn tool_use_id(&self) -> Option<&ToolUseId> {
        if let Self::Call(id) = self { Some(id) } else { None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalChange<'a> {
    /// Waits on the person from then until it closes.
    Opens { approval_id: &'a ApprovalId, request: &'a Request },
    /// Whoever decided it, or nobody, when it was cancelled.
    Closes(&'a ApprovalId),
}

impl ApprovalChange<'_> {
    pub fn approval_id(&self) -> &ApprovalId {
        match self {
            ApprovalChange::Opens { approval_id, .. } | ApprovalChange::Closes(approval_id) => approval_id,
        }
    }
}

impl EventBody {
    /// The hub, a client and an agent's adapter all keep what's open by this.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only `ApprovalRequested` and `ApprovalResolved` open or close an approval"
    )]
    pub fn approval_change(&self) -> Option<ApprovalChange<'_>> {
        match self {
            EventBody::ApprovalRequested { approval_id, request, .. } => {
                Some(ApprovalChange::Opens { approval_id, request })
            }
            EventBody::ApprovalResolved { approval_id, .. } => Some(ApprovalChange::Closes(approval_id)),
            _ => None,
        }
    }
}
