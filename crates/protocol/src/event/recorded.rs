use serde::{Deserialize, Serialize};

use super::{
    About, Again, AgentTask, CommandEnd, CompactionOutcome, ContentBlock, EventTiming, ExitReason, ModelReroute,
    Printed, RequestFailure, TaskChange, TaskOutcome, TokenUsage, Try, TurnOutcome,
};
use crate::attachment::Attachment;
use crate::capability::approvals::{ApprovalMode, Decision, Request};
use crate::model::{
    AgentSessionId, ApprovalId, ClientDevice, ClientMessageId, CommandId, InteractionMode, MessageId, ModelName, Place,
    RunId, Seq, SessionId, SubagentId, TaskId, ToolUseId, UsageLimit,
};
use crate::prompt::{Prompt, PromptFrom};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionEvent {
    pub session_id: SessionId,
    pub seq: Seq,
    /// When the hub recorded the event.
    pub ts_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<EventTiming>,
    /// `None` for what the hub records itself, and in events recorded before runs were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent: Option<SubagentId>,
    pub place: Place,
    /// As the session's record said once the event had changed it. Typing in older events.
    #[serde(default, skip_serializing_if = "InteractionMode::is_typing")]
    pub interaction: InteractionMode,
    /// The agent at this point in the chat. The hub supplies it on turn endings and model reroutes on
    /// both live subscriptions and page reads. Older hubs omit it and keep one agent per chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_by: Option<crate::model::AgentKind>,
    pub body: EventBody,
    /// Only sent when a read asks for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventBody {
    Diagnostic {
        fact: Box<super::diagnostic::Report>,
    },
    /// Until this is recorded a client shows the prompt as pending, and matches it here by `client_msg_id`.
    UserPrompt {
        #[serde(default)]
        client_msg_id: Option<ClientMessageId>,
        #[serde(flatten)]
        prompt: Prompt<Attachment>,
        #[serde(default, skip_serializing_if = "PromptFrom::is_person")]
        from: PromptFrom,
    },
    /// The agent confirmed it took this prompt or compaction request.
    PromptTaken {
        prompt: Seq,
    },
    /// The prompt never reached the agent and won't, since its turn was stopped or the agent went away first.
    PromptDropped {
        prompt: Seq,
    },
    /// Delivery ended without an answer, or Stop withdrew the prompt while it was on its way. The agent may have it. A
    /// late answer adds `PromptTaken` or `PromptDropped`, which replaces this.
    PromptUnconfirmed {
        prompt: Seq,
        withdrawn: bool,
    },
    /// The hub committed a new agent and its settings between turns.
    AgentChanged {
        from: crate::model::AgentKind,
        to: crate::model::AgentKind,
        from_name: String,
        to_name: String,
        history: crate::capability::conversation::HistoryFormat,
    },
    AgentStarted {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        login: Option<super::diagnostic::SuppliedLogin>,
        pid: u32,
        resumed: bool,
        /// Its worker's build, as the worker's hello said. `None` in an older start.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        build: Option<String>,
        /// `None` when it's the same as `build`, or either isn't known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous_build: Option<String>,
        /// What the hub holds the run to. `None` in an older start.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capabilities: Option<Box<crate::capability::Capabilities>>,
    },
    AgentInit {
        /// Codex and Antigravity open the conversation before any turn. Claude sends this at the start of each
        /// turn, which can be the only sign it started one by itself. Older workers always implied a turn.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        launch_only: bool,
        /// A missing conversation was replaced with recent history. Until the first prompt is taken the
        /// replacement can still be empty on disk.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        recovered: bool,
        agent_session_id: Option<AgentSessionId>,
        /// Untrusted, so not a [`ModelName`], which refuses some names as it's read and would fail every read of the
        /// log that reached this event.
        model: Option<String>,
        cwd: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<ApprovalMode>,
        agent_version: Option<String>,
    },
    AgentState {
        state: AgentRunState,
    },
    /// The hub records one too, to take waits on the pull request off once they're over with no agent running.
    AgentTasks {
        tasks: Vec<AgentTask>,
        #[serde(default)]
        stopped: Vec<TaskId>,
    },
    /// Draws nothing, since [`EventBody::AgentTasks`] and [`EventBody::OwnTurn`] are worked out from these.
    TaskChanged {
        task: TaskId,
        change: TaskChange,
        /// Only when this update names the call, which may belong to an earlier run.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        call: Option<ToolUseId>,
        /// Reported at the end even when the agent continues its current turn.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outcome: Option<TaskOutcome>,
    },
    /// The agent started a turn with no prompt. Recorded before anything the turn does.
    OwnTurn(crate::capability::turns::OwnTurn),
    /// Only an older worker of protocol 6 sends it, which the hub drops. An older log holds it, which nothing draws.
    AgentLimits {
        limits: Vec<UsageLimit>,
    },
    SubagentStarted {
        call: ToolUseId,
        /// `None` in an older one, whose events name `call`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subagent: Option<SubagentId>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        prompt: Option<String>,
        #[serde(default)]
        in_background: bool,
    },
    SubagentContext {
        #[serde(rename = "call")]
        subagent: SubagentId,
        tokens: u64,
    },
    SubagentEnded {
        #[serde(rename = "call")]
        subagent: SubagentId,
        outcome: TaskOutcome,
        #[serde(default)]
        report: Option<String>,
        /// `None` from an agent that doesn't say, and in an older one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_tokens: Option<u64>,
    },
    /// Claude sends one of these per content block, sharing `message_id`.
    Assistant {
        message_id: Option<MessageId>,
        #[serde(default, rename = "parent_tool_use_id")]
        subagent: Option<SubagentId>,
        model: Option<String>,
        blocks: Vec<ContentBlock>,
        /// Where the first of `blocks` sits in its message, as the streamed deltas numbered it. `None` when nothing
        /// streamed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        first_index: Option<u32>,
    },
    /// Content the agent itself added on the user's side: tool results and interruption notes.
    AgentUser {
        #[serde(default, rename = "parent_tool_use_id")]
        subagent: Option<SubagentId>,
        blocks: Vec<ContentBlock>,
    },
    /// The agent went on without a result for the call. A result recorded after this stands.
    ToolCallDropped {
        tool_use_id: ToolUseId,
    },
    /// A request went to another model. The agent might make more requests in this turn.
    ModelRerouted(ModelReroute),
    /// A page read includes the later answer or withdrawal, even from another page.
    QuestionAsked {
        question_id: ApprovalId,
        questions: Vec<crate::model::ChatQuestion>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply: Option<Box<crate::model::SentQuestionReply>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        withdrawn: Option<String>,
    },
    QuestionWithdrawn {
        question_id: ApprovalId,
        asked: Seq,
        why: String,
    },
    /// Recorded beside the reply. A page read can include the later decision even if it's on another page.
    GoalBlocked {
        goal: Box<crate::capability::turns::Goal>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resolution: Option<crate::capability::turns::GoalResolution>,
    },
    GoalResolved {
        blocked: Seq,
        resolution: crate::capability::turns::GoalResolution,
    },
    GoalMet(crate::capability::turns::GoalMet),
    TurnEnded {
        outcome: TurnOutcome,
        result: Option<String>,
        #[serde(default)]
        errors: Vec<String>,
        duration_ms: Option<u64>,
        /// Across every launch.
        cost_usd: Option<f64>,
        num_turns: Option<u64>,
        /// Added by the hub, so a client needn't load the turn's start to time it. `None` from the agent, and in older
        /// ends.
        #[serde(default)]
        started_at_ms: Option<i64>,
        /// In the order they first replied. Empty from an agent that doesn't say, and in older ends.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        models: Vec<ModelName>,
        /// Its subagents' left out. `None` from an agent that doesn't say, and in older ends.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tokens: Option<TokenUsage>,
        /// Also kept here so the card can name a reroute outside the loaded part of the log.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        reroutes: Vec<ModelReroute>,
        /// The turn was only a compaction someone asked for, so the compaction says all there is to say of it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        only_compacted: bool,
        /// The [`EventBody::RequestFailed`] before it says why the turn failed, so the turn's end has nothing to add.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        request_failed: bool,
        /// The last reply the agent sent in it. Added by the hub.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply: Option<MessageId>,
    },
    /// The CLI said why in place of the model's reply. A subagent's failing leaves the agent going.
    RequestFailed {
        #[serde(default, rename = "parent_tool_use_id", skip_serializing_if = "Option::is_none")]
        subagent: Option<SubagentId>,
        failure: RequestFailure,
        /// `None` for the first failure in a row, for a subagent's, from the agent, and in older failures.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        again: Option<Again>,
        /// The newest in the row, oldest first, with this one last. Added by the hub, except for a subagent's.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tries: Vec<Try>,
    },
    /// The hub took a command from the agent to run on a connected computer. The hub records everything about it.
    CommandAsked {
        id: CommandId,
        on: ClientDevice,
        command: String,
    },
    /// Its computer said that it runs.
    CommandStarted {
        id: CommandId,
        folder: String,
    },
    CommandEnded {
        id: CommandId,
        end: CommandEnd,
        #[serde(default)]
        printed: Printed,
    },
    ApprovalRequested {
        approval_id: ApprovalId,
        /// Boxed, since few events are approvals, and every event takes the room of the largest.
        request: Box<Request>,
        #[serde(flatten)]
        about: About,
        /// The request is among the agent's own events whichever asks, since it waits on the person.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asked_by: Option<SubagentId>,
    },
    ApprovalResolved {
        approval_id: ApprovalId,
        /// Without any secret answer, as [`Decision::without_secrets`] says. `None` where the request was cancelled.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decision: Option<Box<Decision>>,
        /// The hub decided, as its settings allow what an agent with full access still asks about.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_setting: bool,
    },
    AgentExited {
        reason: ExitReason,
        code: Option<i32>,
        signal: Option<i32>,
        #[serde(default)]
        stderr_tail: Vec<String>,
    },
    /// A notice from the hub or the agent's CLI, whose message can hold Markdown.
    Notice {
        level: NoticeLevel,
        message: String,
        /// A notice from the hub is never a subagent's.
        #[serde(default, rename = "parent_tool_use_id", skip_serializing_if = "Option::is_none")]
        subagent: Option<SubagentId>,
    },
    /// The hub records one when the mode is changed with no agent running, for the next agent to start in.
    AgentMode {
        mode: ApprovalMode,
        /// What it changed from. Added by the hub, and `None` if the agent hadn't said.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<ApprovalMode>,
    },
    /// An agent event with no normalized form. The stored raw line has the details.
    AgentOther {
        kind: String,
        /// `None` in an older one, whose `SessionEvent::subagent` says.
        #[serde(default, rename = "parent_tool_use_id", skip_serializing_if = "Option::is_none")]
        subagent: Option<SubagentId>,
    },
    /// The agent says so again every so often until it's done.
    AgentCompacting {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        written_chars: Option<u64>,
    },
    /// The hub records it only while the agent isn't on a turn, and the agent takes or drops it as it does a prompt,
    /// with `PromptTaken` or `PromptDropped` naming it.
    CompactionAsked {
        /// `None` for one asked for with `session_compact` from a client that sent no ID.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_msg_id: Option<ClientMessageId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keeping: Option<String>,
    },
    AgentCompacted {
        /// `None` for one the agent started itself, and for one a prompt asked for in the agent's own way, such as a
        /// typed `/compact`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asked: Option<Seq>,
        /// What that said to keep, so the compaction can say it without its request.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keeping: Option<String>,
        #[serde(default)]
        outcome: CompactionOutcome,
    },
    /// The hub records it, since only it knows when the request before was sent, whichever process sent it. A request
    /// to another model writes the cache again too, which isn't this.
    CacheExpired {
        #[serde(default)]
        idle_ms: u64,
        /// What every chat shares, such as the tools.
        #[serde(default)]
        read_tokens: u64,
        #[serde(default)]
        written_tokens: u64,
    },
    /// Moving the conversation to another device, or turning the mode off, records nothing.
    ConversationStarted {
        device: ClientDevice,
    },
    #[serde(other)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentRunState {
    #[n(1)]
    Idle,
    #[n(2)]
    Running,
    #[n(3)]
    RequiresAction,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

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
