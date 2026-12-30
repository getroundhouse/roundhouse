//! Shared inputs for scheduling decisions and the hub's dispatch tests.
use protocol::capability::Claimed;
use protocol::capability::approvals::{ApprovalMode, Beyond, Modes, Sandbox};
use protocol::capability::conversation::{ConversationIds, HistoryFormat, Resume};
use protocol::capability::settings::{Effort, Speed};
use protocol::model::{AgentDescription, AgentKind, ModelName, RunId};
use protocol::prompt::{ModelSelection, Prompt, PromptFrom};
use protocol::worker::executions::{AgentRun, Execution, Foreground, Input};

use crate::{Submission, Timing};

pub fn submission(id: &str, timing: Timing) -> Submission {
    Submission::new(id.into(), Prompt::new(format!("do {id}")), PromptFrom::Person, timing)
}

/// A run that accepts steers with the chat's default settings.
pub fn run() -> AgentRun {
    let mut capabilities = protocol::fixtures::claude_claims();
    capabilities.prompts.steer = Some(Claimed {});
    AgentRun {
        id: RunId::new(1),
        selection: ModelSelection {
            agent: AgentKind::Claude,
            model: ModelName::named("opus"),
            effort: Effort::Xhigh,
            speed: Speed::Standard,
        },
        capabilities: Some(capabilities),
        mode: protocol::fixtures::full_access(),
        interaction: protocol::model::InteractionMode::Typing,
        pid: Some(1),
    }
}

pub fn another_agent() -> ModelSelection {
    let model = ModelName::named("gpt-6-luna");
    ModelSelection { agent: AgentKind::Codex, model, effort: Effort::Low, speed: Speed::Fast }
}

/// The hub names its conversations.
pub fn claude() -> AgentDescription {
    taking_over(ConversationIds::Given, protocol::fixtures::claude())
}

/// It names them itself, and has none of Claude's modes.
pub fn codex() -> AgentDescription {
    let described = AgentDescription { kind: AgentKind::Codex, name: "Codex".into(), ..protocol::fixtures::claude() };
    let mut codex = taking_over(ConversationIds::Chosen, described);
    let default = ApprovalMode { beyond: Beyond::Refused, ..protocol::fixtures::full_access() };
    let planning = ApprovalMode { sandbox: Some(Sandbox::ReadOnly), ..protocol::fixtures::plan_mode() };
    codex.capabilities.approvals.modes = Some(Modes { default, others: vec![planning] });
    codex
}

fn taking_over(ids: ConversationIds, mut agent: AgentDescription) -> AgentDescription {
    let conversation = &mut agent.capabilities.conversation;
    conversation.resume = Some(Resume { ids });
    conversation.handoff = Some(HistoryFormat::Messages);
    agent
}

pub fn starting() -> Execution {
    let run = AgentRun { capabilities: None, pid: None, ..run() };
    Execution { run: Some(run), foreground: Foreground::Starting, ..Execution::without_an_agent() }
}

pub fn running() -> Execution {
    Execution { run: Some(run()), foreground: Foreground::Running { turn: 1 }, ..Execution::without_an_agent() }
}

/// Mid-turn, while the agent can't take a prompt.
pub fn busy() -> Execution {
    Execution { input: Input::Unavailable, ..running() }
}

pub fn idle() -> Execution {
    Execution { foreground: Foreground::Idle, ..running() }
}
