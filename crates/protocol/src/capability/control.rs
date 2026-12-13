use serde::{Deserialize, Serialize};

use super::approvals::{self, Decision};
use super::context::Keeping;
use super::conversation::PromptPoint;
use super::prompts::Extras;
use super::settings::{self, Settings};
use super::setup::ServerName;
use super::turns::{self, ReviewTarget};
use super::{Capabilities, Capability, background, calls, context, conversation, prompts, setup};
use crate::attachment::AttachmentFile;
use crate::model::{ApprovalId, Seq, TaskId, ToolServerId};
use crate::prompt::Prompt;
use crate::worker::TOOLS_SERVER;

/// What it names by a [`Seq`] is recorded first. It has no variant for one this build doesn't know, since each new one,
/// and every new value of one, needs its own capability, which no run from an older build claims.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "control", rename_all = "snake_case")]
pub enum Control {
    /// Each of its files has been written into the worktree first.
    Prompt {
        seq: Seq,
        prompt: Prompt<AttachmentFile>,
        #[serde(default)]
        extras: Extras,
    },
    Note {
        seq: Seq,
        prompt: Prompt<AttachmentFile>,
    },
    Aside {
        asked: Seq,
        question: String,
    },
    Cancel,
    Decide {
        approval: ApprovalId,
        decision: Decision,
    },
    Overrule {
        approval: ApprovalId,
    },
    Compact {
        asked: Seq,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keeping: Option<String>,
    },
    Change(Settings),
    Rewind {
        before: PromptPoint,
    },
    UndoRewind,
    RestoreFiles {
        since: PromptPoint,
    },
    PreviewRestoreFiles {
        since: PromptPoint,
    },
    /// Runs a command for the person, in the conversation.
    RunCommand {
        asked: Seq,
        command: String,
    },
    /// A schedule included.
    StopTask {
        task: TaskId,
    },
    ReadTaskOutput {
        task: TaskId,
    },
    /// Never Roundhouse's tool server, as [`Control::allowed`] says.
    Reconnect {
        server: ServerName,
    },
    /// Never Roundhouse's tool server, as [`Control::allowed`] says.
    Reload {
        server: ServerName,
    },
    SignInToServer {
        server: ServerName,
    },
    /// Every one of the hub's tool servers the agent is to have, by ID, each of which its worker gives as it serves it.
    /// Roundhouse's own isn't one of them, and the agent keeps it.
    SetToolServers {
        servers: Vec<ToolServerId>,
    },
    SetGoal {
        objective: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        budget_tokens: Option<u64>,
    },
    PauseGoal {
        target: turns::GoalTarget,
    },
    ResumeGoal {
        target: turns::GoalTarget,
    },
    SetGoalBudget {
        target: turns::GoalTarget,
        budget_tokens: Option<u64>,
    },
    ClearGoal {
        target: turns::GoalTarget,
    },
    Review {
        asked: Seq,
        target: ReviewTarget,
    },
    ReadRules,
    /// An adapter whose agent pushes its models, rather than answering a query, reports the newest list it gave.
    ListModels,
    ListOutside,
    /// Sent only when the chat's conversation mode changes, and not when the conversation moves to another device.
    Interaction {
        mode: crate::model::InteractionMode,
    },
}

impl Control {
    pub fn needs(&self) -> Vec<Capability> {
        let one = |capability: Capability| vec![capability];
        match self {
            Control::Prompt { extras, .. } => extras.needs(),
            Control::Note { .. } => one(prompts::Capability::Notes.into()),
            Control::Aside { .. } => one(prompts::Capability::Asides.into()),
            Control::Cancel => one(turns::Capability::Cancel.into()),
            Control::Decide { decision, .. } => decision.needs(),
            Control::Overrule { .. } => one(approvals::Capability::Overrule.into()),
            Control::Compact { .. } => one(context::Capability::Compaction.into()),
            Control::Change(settings) => {
                let mut needs = settings.needs();
                needs.push(settings::Capability::LiveChanges.into());
                needs
            }
            Control::Rewind { .. } => one(conversation::Capability::Rewind.into()),
            Control::UndoRewind => one(conversation::Capability::UndoRewind.into()),
            Control::RestoreFiles { .. } => one(conversation::Capability::RestoreFiles.into()),
            Control::PreviewRestoreFiles { .. } => one(conversation::Capability::PreviewRestoreFiles.into()),
            Control::RunCommand { .. } => one(calls::Capability::PersonCommands.into()),
            Control::StopTask { .. } => one(background::Capability::StopTasks.into()),
            Control::ReadTaskOutput { .. } => one(background::Capability::TaskOutput.into()),
            Control::Reconnect { .. } => one(setup::Capability::ToolServerReconnect.into()),
            Control::Reload { .. } => one(setup::Capability::ToolServerReload.into()),
            Control::SignInToServer { .. } => one(setup::Capability::ToolServerSignIn.into()),
            Control::SetToolServers { .. } => one(setup::Capability::ToolServerChanges.into()),
            Control::SetGoal { .. }
            | Control::PauseGoal { .. }
            | Control::ResumeGoal { .. }
            | Control::SetGoalBudget { .. }
            | Control::ClearGoal { .. } => one(turns::Capability::Goals.into()),
            Control::Review { .. } => one(turns::Capability::Reviews.into()),
            Control::ReadRules => one(approvals::Capability::Rules.into()),
            Control::ListModels => one(settings::Capability::DiscoveredModels.into()),
            Control::ListOutside => one(conversation::Capability::Import.into()),
            Control::Interaction { .. } => one(super::output::Capability::CoverLines.into()),
        }
    }

    /// What a worker keeps of an agent's line, since the log's untaken prompts and requests are those two.
    #[must_use]
    pub fn line_seq(&self) -> Option<Seq> {
        if let Control::Prompt { seq, .. } = self {
            Some(*seq)
        } else if let Control::Compact { asked, .. } = self {
            Some(*asked)
        } else {
            None
        }
    }

    /// No run is asked to connect again to [`TOOLS_SERVER`], since Claude stops asking after that server's tasks for
    /// about 5 s, and until another reconnect works where one fails, which strands them. The browser's server has no
    /// tasks, so a run may be asked to connect to it again.
    pub fn allowed(&self, claims: &Capabilities) -> bool {
        if !claims.has_all(self.needs()) {
            return false;
        }
        if let Control::Decide { decision, .. } = self {
            return decision.allowed(claims);
        }
        if let Control::Change(settings) = self {
            return settings.allowed_live(claims);
        }
        if let Control::Compact { keeping: Some(_), .. } = self {
            return claims.context.compaction.is_some_and(|compaction| compaction.keeping == Keeping::Read);
        }
        if let Control::Reconnect { server } | Control::Reload { server } = self {
            return server.as_str() != TOOLS_SERVER;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Capabilities, Claimed};
    use super::*;

    #[test]
    fn a_run_is_asked_to_connect_again_only_where_it_claims_it_can_and_never_to_roundhouses_own_server() {
        let asks =
            |server: &str| [Control::Reconnect { server: server.into() }, Control::Reload { server: server.into() }];
        let allowed = |server: &str, claims: &Capabilities| asks(server).map(|control| control.allowed(claims));
        let mut claims = Capabilities::default();
        claims.setup.tool_servers = Some(Claimed {});
        assert_eq!(
            allowed("docs", &claims),
            [false, false],
            "a run of an earlier build only says how its servers stand"
        );

        claims.setup.tool_server_reconnect = Some(Claimed {});
        assert_eq!(allowed("docs", &claims), [true, false], "as Codex's, which leaves a connected one as it is");
        claims.setup.tool_server_reload = Some(Claimed {});

        assert_eq!(allowed("docs", &claims), [true, true]);
        assert_eq!(allowed(TOOLS_SERVER, &claims), [false, false]);
        assert_eq!(allowed(crate::worker::BROWSER_SERVER, &claims), [true, true], "it has no tasks to strand");
        assert_eq!(allowed(crate::worker::COMPUTER_SERVER, &claims), [true, true], "nor has it");
    }
}
