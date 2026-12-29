//! Declare the safe payload and how a reader identifies it together. The display uses the
//! title and the same fields as the tool. No adapter text or opaque provider IDs belong here.

use protocol::capability::approvals::ApprovalMode;
use protocol::event::diagnostic::Report;
use protocol::event::titles::{Outcome, Reason, Transition};
use protocol::event::{
    Again, AgentRunState, ExitReason, FailureKind, TaskChange, TaskOutcome, TokenUsage, TurnOutcome,
};
use protocol::model::{AgentKind, Seq};

use super::attributes::{Attributes, attributes};
use super::{Approval, Block, Compaction, Launch, Resolution, Sender, SettingId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Hub,
    Worker,
    Agent,
    Unknown,
}

impl Source {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Hub => "hub",
            Self::Worker => "worker",
            Self::Agent => "agent",
            Self::Unknown => "unknown",
        }
    }
}

macro_rules! categories {
    ($($item:ident => $key:literal),+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Category { $($item,)+ Unknown }

        impl Category {
            pub const KEYS: &[&str] = &[$($key,)+];

            pub fn parse(name: &str) -> Option<Self> {
                match name { $($key => Some(Self::$item),)+ _ => None }
            }

            pub(crate) fn key(self) -> &'static str {
                match self { $(Self::$item => $key,)+ Self::Unknown => "unknown" }
            }
        }
    }
}

categories! {
    Run => "run", Worker => "worker", Delivery => "delivery", Login => "login", Model => "model",
    Titles => "titles", Tools => "tools", Work => "work", Context => "context", Resources => "resources"
}

struct Description {
    kind: &'static str,
    category: Category,
    source: Source,
    title: &'static str,
}

// Destructure every field of a report. A new stored field must be reviewed here before it can be shown.
macro_rules! catalog {
    (
        reports { $($report:ident { $($column:ident),* } => $id:literal, $group:ident, $origin:ident, $label:literal;)* }
        projections { $($variant:ident { $($field:ident : $ty:ty),* $(,)? } => $name:literal, $category:ident, $source:ident, $title:literal;)* }
    ) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum Fact {
            Report(Report),
            $($variant { $($field: $ty),* },)*
        }

        impl Fact {
            pub const KINDS: &[&str] = &[$($id,)* $($name,)*];

            pub fn attributes(&self) -> Attributes<'_> {
                match self {
                    $(Self::Report(Report::$report { $($column),* }) => attributes!($($column),*),)*
                    Self::Report(Report::Unknown) => Vec::new(),
                    $(Self::$variant { $($field),* } => attributes!($($field),*),)*
                }
            }

            fn description(&self) -> Description {
                match self {
                    $(Self::Report(Report::$report { .. }) => Description {
                        kind: $id, category: Category::$group, source: Source::$origin, title: $label,
                    },)*
                    Self::Report(Report::Unknown) => Description {
                        kind: "unknown", category: Category::Unknown, source: Source::Unknown, title: "Unknown event",
                    },
                    $(Self::$variant { .. } => Description {
                        kind: $name, category: Category::$category, source: Source::$source, title: $title,
                    },)*
                }
            }
        }
    };
}

catalog! {
    reports {
        LaunchRequested { initiator, source } => "launch_requested", Run, Hub, "Launch requested";
        RestartRequested { initiator } => "restart_requested", Run, Hub, "Restart requested";
        WorkerDisconnected { reason } => "worker_disconnected", Worker, Hub, "Worker disconnected";
        WorkerReconnected { outage_ms, replayed } => "worker_reconnected", Worker, Hub, "Worker reconnected";
        WorkerUpdateWaiting {} => "worker_update_waiting", Worker, Hub, "Worker update waiting";
        WorkerReplaced { reason } => "worker_replaced", Worker, Hub, "Worker replaced";
        RunRecovered {} => "run_recovered", Worker, Hub, "Run recovered";
        QueueChanged { change, depth } => "queue_changed", Delivery, Hub, "Queue changed";
        PromptDispatched { prompt_seq } => "prompt_dispatched", Delivery, Hub, "Prompt sent";
        HelperGap {} => "helper_gap", Login, Worker, "Credential reports missing";
        RecordingGap {} => "recording_gap", Run, Hub, "Diagnostic reports missing";
        CredentialRequested { attempt, route, can_reuse } => "credential_requested", Login, Worker, "Access requested";
        CredentialSupplied { attempt, supply, expires_at_ms, resolution, changed, elapsed_ms } => "credential_supplied", Login, Hub, "Access supplied";
        CredentialFailed { attempt, stage, code, elapsed_ms } => "credential_failed", Login, Hub, "Access request failed";
        HelperCompleted { attempt, supply, stage, result, elapsed_ms } => "helper_completed", Login, Worker, "Credential command finished";
        RequestCompleted { duration_ms, first_response_ms } => "request_completed", Model, Agent, "Request completed";
        RetryFinished { attempts, elapsed_ms, http_status, recovered } => "retry_finished", Model, Agent, "Retries ended";
        ServerStateChanged { server, state, tools } => "server_state_changed", Tools, Agent, "Tool server changed";
        ServerReloadRequested {} => "server_reload_requested", Tools, Hub, "Tool reload requested";
        ServerReloadFinished { success, elapsed_ms } => "server_reload_finished", Tools, Worker, "Tool reload finished";
        ResourceFault { fault, scope, bytes, limit_bytes } => "resource_fault", Resources, Worker, "Resource fault";
    }
    projections {
        ChatTitleChecked {
            turn_seq: Option<Seq>, workspace_named: bool, issue_headline_included: bool,
            agent: AgentKind, model: Option<SettingId>, effort: Option<SettingId>,
            outcome: Outcome, reason: Option<Reason>, duration_ms: u64, transition: Option<Transition>,
            input_turn_seqs: Vec<Seq>, prior_summary_seq: Option<Seq>,
        } => "chat_title_checked", Titles, Hub, "Chat title checked";
        WorkspaceTitleChecked {
            agent: Option<AgentKind>, model: Option<SettingId>, effort: Option<SettingId>,
            outcome: Outcome, reason: Option<Reason>, duration_ms: u64,
            chats: Option<u64>, summaries: Option<u64>, changed_titles: u64,
        } => "workspace_title_checked", Titles, Hub, "Workspace title checked";
        AgentChanged { from: AgentKind, to: AgentKind } => "agent_changed", Run, Hub, "Agent changed";
        AgentStarted { pid: u32, resumed: bool, login: Option<Launch> } => "agent_started", Run, Hub, "Agent started";
        AgentInit { launch_only: bool, mode: Option<ApprovalMode> } => "agent_init", Run, Agent, "Agent initialized";
        AgentState { state: AgentRunState } => "agent_state", Run, Agent, "Agent state changed";
        AgentMode { mode: ApprovalMode } => "agent_mode", Run, Hub, "Approval mode changed";
        AgentExited { reason: ExitReason, code: Option<i32>, signal: Option<i32> } => "agent_exited", Run, Hub, "Agent exited";
        QuestionAsked {} => "question_asked", Delivery, Agent, "Question asked";
        QuestionWithdrawn { asked: Seq } => "question_withdrawn", Delivery, Hub, "Question withdrawn";
        UserPrompt { from: Sender } => "user_prompt", Delivery, Hub, "Prompt accepted";
        PromptTaken { prompt_seq: Seq } => "prompt_taken", Delivery, Worker, "Prompt taken";
        PromptDropped { prompt_seq: Seq } => "prompt_dropped", Delivery, Hub, "Prompt dropped";
        PromptUnconfirmed { prompt_seq: Seq, withdrawn: bool } => "prompt_unconfirmed", Delivery, Hub, "Prompt delivery unconfirmed";
        OwnTurn {} => "own_turn", Delivery, Agent, "Agent started a turn";
        ApprovalRequested { asks: Approval, by_subagent: bool } => "approval_requested", Delivery, Agent, "Approval requested";
        ApprovalResolved { resolution: Resolution, by_setting: bool } => "approval_resolved", Delivery, Hub, "Approval resolved";
        Assistant { blocks: Vec<Block> } => "assistant", Delivery, Agent, "Assistant message";
        AgentUser { blocks: Vec<Block> } => "agent_user", Delivery, Agent, "Agent input";
        ModelRerouted { after_models: u64, after_ms: Option<u64> } => "model_rerouted", Model, Agent, "Model changed";
        RequestFailed {
            failure_kind: FailureKind, http_status: Option<u16>, again: Option<Again>, resets_at_ms: Option<i64>,
        } => "request_failed", Model, Agent, "Request failed";
        TurnEnded {
            outcome: TurnOutcome, duration_ms: Option<u64>, tokens: Option<TokenUsage>, only_compacted: bool, request_failed: bool,
        } => "turn_ended", Model, Agent, "Turn ended";
        ToolCallDropped {} => "tool_call_dropped", Tools, Hub, "Tool call dropped";
        CommandAsked {} => "remote_command_asked", Tools, Hub, "Remote command requested";
        CommandStarted {} => "remote_command_started", Tools, Hub, "Remote command started";
        CommandEnded { exit_code: Option<i32> } => "remote_command_ended", Tools, Hub, "Remote command ended";
        AgentTasks { active: usize, stopped: usize } => "agent_tasks", Work, Hub, "Background tasks changed";
        TaskChanged { change: TaskChange } => "task_changed", Work, Agent, "Task changed";
        SubagentStarted { in_background: bool } => "subagent_started", Work, Agent, "Subagent started";
        SubagentEnded { outcome: TaskOutcome, context_tokens: Option<u64> } => "subagent_ended", Work, Agent, "Subagent ended";
        GoalBlocked {} => "goal_blocked", Work, Agent, "Goal blocked";
        GoalResolved { blocked: Seq } => "goal_resolved", Work, Hub, "Goal resolved";
        GoalMet {} => "goal_met", Work, Agent, "Goal met";
        SubagentContext { tokens: u64 } => "subagent_context", Context, Agent, "Subagent context";
        CompactionAsked {} => "compaction_asked", Context, Hub, "Compaction requested";
        AgentCompacting { written_chars: Option<u64> } => "agent_compacting", Context, Agent, "Compacting context";
        AgentCompacted { asked: Option<Seq>, outcome: Compaction } => "agent_compacted", Context, Agent, "Compaction ended";
        CacheExpired { idle_ms: u64, read_tokens: u64, written_tokens: u64 } => "cache_expired", Context, Hub, "Cache expired";
    }
}

impl Fact {
    pub fn kind(&self) -> &'static str {
        self.description().kind
    }

    pub fn title(&self) -> &'static str {
        self.description().title
    }

    pub fn source(&self) -> Source {
        self.description().source
    }

    /// Keep each message as one event, even if a CLI put several calls in it.
    pub fn blocks(&self) -> &[Block] {
        if let Self::Assistant { blocks } | Self::AgentUser { blocks } = self { blocks } else { &[] }
    }

    pub fn category(&self) -> Category {
        if !self.blocks().is_empty() {
            return Category::Tools;
        }
        self.description().category
    }
}
