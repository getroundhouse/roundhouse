use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::account::Credits;
use super::approvals::{Denied, Rule, Verdict};
use super::calls::output::FileOutcome;
use super::conversation::Outside;
use super::output::{CallSummary, CoverLine, CoverWait, Rerouted, Retracted, Retrying, TodoList};
use super::prompts::{AgentCommand, ListedSkill};
use super::settings::{ModelOffer, Persona, Speed, StyleName};
use super::setup::{HookRun, ToolServerState};
use super::turns::{Finding, Goal};
use super::{
    Capability, account, approvals, background, calls, context, conversation, output, prompts, settings, setup, turns,
};
use crate::model::limits::{Limit, LimitId};
use crate::model::{ApprovalId, CacheRequest, ContextUsage, Seq, TaskId, ToolUseId};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "report", rename_all = "snake_case")]
pub enum Report {
    /// Whole.
    Commands {
        commands: Vec<AgentCommand>,
    },
    Skills {
        skills: Vec<ListedSkill>,
    },
    Personas {
        personas: Vec<Persona>,
    },
    Styles {
        styles: Vec<StyleName>,
    },
    /// Whole.
    Models {
        models: Vec<ModelOffer>,
    },
    /// When it isn't the one chosen, or `None` once it is again.
    Speed {
        speed: Option<Speed>,
    },
    Aside {
        asked: Seq,
        answer: String,
    },
    ThinkingProgress {
        tokens: u64,
    },
    Todos(TodoList),
    /// Whole.
    TurnChanges {
        files: Vec<FileOutcome>,
    },
    Rerouted(Rerouted),
    Retrying(Retrying),
    Retracted(Retracted),
    Suggestion {
        prompt: String,
    },
    CallSummary(CallSummary),
    Notification {
        text: String,
    },
    Covering(CoverLine),
    Covered {
        wait: CoverWait,
    },
    CallProgress {
        call: ToolUseId,
        progress: Progress,
    },
    /// Resolves the request.
    Verdict {
        approval: ApprovalId,
        verdict: Verdict,
    },
    Denied(Denied),
    /// Whole.
    Rules {
        rules: Vec<Rule>,
    },
    /// `files` are those put back, for a run whose rewinds do.
    Rewound {
        before: Seq,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<FileOutcome>,
    },
    RewindUndone,
    FilesRestored {
        files: Vec<FileOutcome>,
    },
    WouldRestoreFiles {
        paths: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        insertions: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        deletions: Option<u32>,
    },
    /// `None` once there's none.
    Goal {
        goal: Option<Goal>,
    },
    Findings {
        findings: Vec<Finding>,
    },
    /// The agent's reply, as the JSON its prompt's schema asked for.
    Reply {
        json: Value,
    },
    /// What it has printed so far.
    TaskOutput {
        task: TaskId,
        output: String,
    },
    /// Calls whose results were dropped from the context.
    Pruned {
        calls: Vec<ToolUseId>,
    },
    InstructionFiles {
        paths: Vec<String>,
    },
    ToolServers {
        servers: Vec<ToolServerState>,
    },
    /// Catalogs and icons that arrived after the agent named its servers. A refresh here
    /// says nothing about whether the agent has finished reloading.
    ToolServerDetails {
        servers: Vec<ToolServerState>,
    },
    Hook(HookRun),
    /// What the agent heard of its account's limits, each with an ID that's the same each time the agent says it.
    AccountLimits {
        limits: Vec<Limit>,
        /// Whether `limits` holds every limit the account has, so one the hub heard of earlier that isn't among them
        /// has gone.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        complete: bool,
        /// The IDs of limits the agent says the account no longer has, for a report that isn't `complete`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        gone: Vec<LimitId>,
    },
    Credits(Credits),
    /// How much of the context is used, as of the agent's newest request to its model.
    Context {
        context: ContextUsage,
    },
    /// What one of the agent's requests, not a subagent's, read from the cache and wrote to it, said as the model
    /// started to answer.
    Cache {
        request: CacheRequest,
    },
    /// Whole.
    Outside {
        conversations: Vec<Outside>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "progress", rename_all = "snake_case")]
pub enum Progress {
    /// What a command printed.
    Output { text: String },
    /// How far it has got, such as a tool server says.
    Message { text: String },
    /// The call's input, as much of it as has streamed.
    Input { json: String },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeper {
    /// An event in the session's log.
    Log,
    /// The hub keeps the newest for the session, as an observation or on its record, and announces when it changes.
    Session,
    /// The hub keeps the newest on the account's record, since agents in any workspace can run under the account.
    Account,
    /// Kept nowhere, since what it shows is recorded once it's done.
    Shown,
    /// An answer to the hub's own asking, which nothing keeps.
    Answer,
}

impl Report {
    /// `None` for one this build doesn't know, which the hub drops.
    pub fn needs(&self) -> Option<Capability> {
        let needs: Capability = match self {
            Report::Commands { .. } => prompts::Capability::Commands.into(),
            Report::Skills { .. } => prompts::Capability::Skills.into(),
            Report::Personas { .. } => settings::Capability::Personas.into(),
            Report::Styles { .. } => settings::Capability::Styles.into(),
            Report::Models { .. } => settings::Capability::DiscoveredModels.into(),
            Report::Speed { .. } => settings::Capability::Speed.into(),
            Report::Aside { .. } => prompts::Capability::Asides.into(),
            Report::ThinkingProgress { .. } => output::Capability::ThinkingProgress.into(),
            Report::Todos(_) => output::Capability::Todos.into(),
            Report::TurnChanges { .. } => output::Capability::TurnChanges.into(),
            Report::Rerouted(_) => output::Capability::Rerouting.into(),
            Report::Retrying(_) => output::Capability::Retries.into(),
            Report::Retracted(_) => output::Capability::Retractions.into(),
            Report::Suggestion { .. } => output::Capability::Suggestions.into(),
            Report::CallSummary(_) => output::Capability::CallSummaries.into(),
            Report::Notification { .. } => output::Capability::Notifications.into(),
            Report::Covering(_) | Report::Covered { .. } => output::Capability::CoverLines.into(),
            Report::CallProgress { progress: Progress::Input { .. }, .. } => calls::Capability::StreamInput.into(),
            Report::CallProgress { .. } => calls::Capability::Progress.into(),
            Report::Verdict { .. } => approvals::Capability::ReviewVerdicts.into(),
            Report::Denied(_) => approvals::Capability::Denials.into(),
            Report::Rules { .. } => approvals::Capability::Rules.into(),
            Report::Rewound { .. } => conversation::Capability::Rewind.into(),
            Report::RewindUndone => conversation::Capability::UndoRewind.into(),
            Report::FilesRestored { .. } => conversation::Capability::RestoreFiles.into(),
            Report::WouldRestoreFiles { .. } => conversation::Capability::PreviewRestoreFiles.into(),
            Report::Goal { .. } => turns::Capability::Goals.into(),
            Report::Findings { .. } => turns::Capability::ReviewFindings.into(),
            Report::Reply { .. } => prompts::Capability::StructuredReply.into(),
            Report::TaskOutput { .. } => background::Capability::TaskOutput.into(),
            Report::Pruned { .. } => context::Capability::Pruning.into(),
            Report::InstructionFiles { .. } => setup::Capability::InstructionFiles.into(),
            Report::ToolServers { .. } | Report::ToolServerDetails { .. } => setup::Capability::ToolServers.into(),
            Report::Hook(_) => setup::Capability::Hooks.into(),
            Report::AccountLimits { .. } => account::Capability::Limits.into(),
            Report::Credits(_) => account::Capability::Credits.into(),
            Report::Context { .. } => context::Capability::Usage.into(),
            Report::Cache { .. } => context::Capability::Cache.into(),
            Report::Outside { .. } => conversation::Capability::Import.into(),
            Report::Unknown => return None,
        };
        Some(needs)
    }

    pub fn allowed(&self, claims: &super::Capabilities) -> bool {
        self.needs().is_some_and(|needs| claims.has(needs))
    }

    pub fn keeper(&self) -> Keeper {
        match self {
            Report::Aside { .. }
            | Report::Rerouted(_)
            | Report::Retrying(_)
            | Report::Retracted(_)
            | Report::CallSummary(_)
            | Report::Notification { .. }
            | Report::Verdict { .. }
            | Report::Denied(_)
            | Report::Rewound { .. }
            | Report::RewindUndone
            | Report::FilesRestored { .. }
            | Report::Findings { .. }
            | Report::Reply { .. }
            | Report::Pruned { .. }
            | Report::Hook(_) => Keeper::Log,
            Report::Commands { .. }
            | Report::Skills { .. }
            | Report::Personas { .. }
            | Report::Styles { .. }
            | Report::Speed { .. }
            | Report::Todos(_)
            | Report::TurnChanges { .. }
            | Report::Suggestion { .. }
            | Report::Rules { .. }
            | Report::Models { .. }
            | Report::Goal { .. }
            | Report::InstructionFiles { .. }
            | Report::ToolServers { .. }
            | Report::ToolServerDetails { .. }
            | Report::Context { .. }
            | Report::Cache { .. } => Keeper::Session,
            Report::AccountLimits { .. } | Report::Credits(_) => Keeper::Account,
            Report::ThinkingProgress { .. }
            | Report::CallProgress { .. }
            | Report::Covering(_)
            | Report::Covered { .. } => Keeper::Shown,
            Report::WouldRestoreFiles { .. } | Report::TaskOutput { .. } | Report::Outside { .. } | Report::Unknown => {
                Keeper::Answer
            }
        }
    }
}
