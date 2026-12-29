use crate::attachment::Attachment;
use crate::capability::approvals::{ApprovalMode, Decision};
use crate::event::{
    Again, CompactionOutcome, ContentBlock, ExitReason, ModelReroute, NoticeLevel, RequestFailure, TaskChange,
    TaskOutcome, TokenUsage, Try, TurnOutcome,
};
use crate::model::{ApprovalId, ClientMessageId, MessageId, ModelName, Seq, SubagentId, TaskId, ToolUseId};
use crate::prompt::{Prompt, PromptFrom};

#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    #[n(41)]
    ChatTitleChecked(#[n(1)] Box<crate::event::titles::ChatTitleCheck>),
    #[n(42)]
    WorkspaceTitleChecked(#[n(1)] Box<crate::event::titles::WorkspaceTitleCheck>),
    #[n(1)]
    Diagnostic {
        #[n(1)]
        fact: Box<crate::event::diagnostic::Report>,
    },
    #[n(2)]
    UserPrompt {
        #[n(1)]
        client_msg_id: Option<ClientMessageId>,
        #[n(2)]
        prompt: Prompt<Attachment>,
        #[n(3)]
        from: PromptFrom,
    },
    #[n(3)]
    PromptTaken {
        #[n(1)]
        prompt: Seq,
    },
    #[n(4)]
    PromptDropped {
        #[n(1)]
        prompt: Seq,
    },
    #[n(5)]
    AgentChanged {
        #[n(1)]
        from: crate::model::AgentKind,
        #[n(2)]
        to: crate::model::AgentKind,
        #[n(3)]
        from_name: String,
        #[n(4)]
        to_name: String,
        #[n(5)]
        history: crate::capability::conversation::HistoryFormat,
    },
    #[n(6)]
    AgentStarted {
        #[n(1)]
        pid: u32,
        #[n(2)]
        resumed: bool,
        #[n(3)]
        build: Option<String>,
        #[n(4)]
        previous_build: Option<String>,
        #[n(5)]
        login: Option<crate::event::diagnostic::SuppliedLogin>,
        #[n(6)]
        capabilities: Option<Box<crate::capability::Capabilities>>,
    },
    #[n(7)]
    AgentInit {
        #[n(1)]
        launch_only: bool,
        #[n(2)]
        recovered: bool,
        #[n(3)]
        mode: Option<ApprovalMode>,
    },
    #[n(8)]
    AgentState {
        #[n(1)]
        state: crate::event::AgentRunState,
    },
    #[n(9)]
    AgentTasks {
        #[n(1)]
        tasks: Vec<crate::event::AgentTask>,
        #[n(2)]
        stopped: Vec<TaskId>,
    },
    #[n(10)]
    TaskChanged {
        #[n(1)]
        task: TaskId,
        #[n(2)]
        change: TaskChange,
        #[n(3)]
        call: Option<ToolUseId>,
        #[n(4)]
        outcome: Option<TaskOutcome>,
    },
    #[n(11)]
    OwnTurn(#[n(1)] crate::capability::turns::OwnTurn),
    #[n(13)]
    SubagentStarted {
        #[n(1)]
        call: ToolUseId,
        #[n(2)]
        subagent: Option<SubagentId>,
        #[n(3)]
        kind: Option<String>,
        #[n(4)]
        description: Option<String>,
        #[n(5)]
        prompt: Option<String>,
        #[n(6)]
        in_background: bool,
    },
    #[n(14)]
    SubagentContext {
        #[n(1)]
        subagent: SubagentId,
        #[n(2)]
        tokens: u64,
    },
    #[n(15)]
    SubagentEnded {
        #[n(1)]
        subagent: SubagentId,
        #[n(2)]
        outcome: TaskOutcome,
        #[n(3)]
        report: Option<String>,
        #[n(4)]
        context_tokens: Option<u64>,
    },
    #[n(16)]
    Assistant {
        #[n(1)]
        message_id: Option<MessageId>,
        #[n(2)]
        model: Option<String>,
        #[n(3)]
        first_index: Option<u32>,
        #[n(4)]
        block: Option<ContentBlock>,
    },
    #[n(17)]
    AgentUser {
        #[n(1)]
        block: Option<ContentBlock>,
    },
    #[n(18)]
    ToolCallDropped {
        #[n(1)]
        tool_use_id: ToolUseId,
    },
    #[n(19)]
    ModelRerouted(#[n(1)] ModelReroute),
    #[n(20)]
    QuestionAsked {
        #[n(1)]
        question_id: ApprovalId,
        #[n(2)]
        questions: Vec<crate::model::ChatQuestion>,
        #[n(3)]
        reply: Option<Box<crate::model::SentQuestionReply>>,
        #[n(4)]
        withdrawn: Option<String>,
    },
    #[n(21)]
    QuestionWithdrawn {
        #[n(1)]
        question_id: ApprovalId,
        #[n(2)]
        asked: Seq,
        #[n(3)]
        why: String,
    },
    #[n(22)]
    GoalBlocked {
        #[n(1)]
        goal: Box<crate::capability::turns::Goal>,
        #[n(2)]
        resolution: Option<crate::capability::turns::GoalResolution>,
    },
    #[n(23)]
    GoalResolved {
        #[n(1)]
        blocked: Seq,
        #[n(2)]
        resolution: crate::capability::turns::GoalResolution,
    },
    #[n(24)]
    GoalMet(#[n(1)] crate::capability::turns::GoalMet),
    #[n(25)]
    TurnEnded {
        #[n(1)]
        outcome: TurnOutcome,
        #[n(2)]
        errors: Vec<String>,
        #[n(3)]
        duration_ms: Option<u64>,
        #[n(4)]
        cost_usd: Option<f64>,
        #[n(5)]
        num_turns: Option<u64>,
        #[n(6)]
        started_at_ms: Option<i64>,
        #[n(7)]
        models: Vec<ModelName>,
        #[n(8)]
        tokens: Option<TokenUsage>,
        #[n(9)]
        reroutes: Vec<ModelReroute>,
        #[n(10)]
        only_compacted: bool,
        #[n(11)]
        request_failed: bool,
        #[n(12)]
        result: Option<String>,
        #[n(13)]
        reply: Option<MessageId>,
    },
    #[n(26)]
    RequestFailed {
        #[n(1)]
        failure: RequestFailure,
        #[n(2)]
        again: Option<Again>,
        #[n(3)]
        #[cbor(default)]
        tries: Vec<Try>,
    },
    #[n(27)]
    ApprovalRequested {
        #[n(1)]
        approval_id: ApprovalId,
        #[n(2)]
        #[cbor(with = "super::agent")]
        request: Box<crate::capability::approvals::Request>,
        #[n(3)]
        tool_use_id: Option<ToolUseId>,
        #[n(4)]
        asked_by: Option<SubagentId>,
    },
    #[n(28)]
    ApprovalResolved {
        #[n(1)]
        approval_id: ApprovalId,
        #[n(2)]
        #[cbor(with = "super::agent")]
        decision: Option<Box<Decision>>,
        #[n(3)]
        by_setting: bool,
    },
    #[n(29)]
    AgentExited {
        #[n(1)]
        reason: ExitReason,
        #[n(2)]
        code: Option<i32>,
        #[n(3)]
        signal: Option<i32>,
        #[n(4)]
        stderr_tail: Vec<String>,
    },
    #[n(30)]
    Notice {
        #[n(1)]
        level: NoticeLevel,
        #[n(2)]
        message: String,
    },
    #[n(31)]
    AgentMode {
        #[n(1)]
        mode: ApprovalMode,
        #[n(2)]
        from: Option<ApprovalMode>,
    },
    #[n(33)]
    AgentCompacting {
        #[n(1)]
        written_chars: Option<u64>,
    },
    #[n(34)]
    CompactionAsked {
        #[n(1)]
        client_msg_id: Option<ClientMessageId>,
        #[n(2)]
        keeping: Option<String>,
    },
    #[n(35)]
    AgentCompacted {
        #[n(1)]
        asked: Option<Seq>,
        #[n(2)]
        keeping: Option<String>,
        #[n(3)]
        outcome: CompactionOutcome,
    },
    #[n(36)]
    CacheExpired {
        #[n(1)]
        idle_ms: u64,
        #[n(2)]
        read_tokens: u64,
        #[n(3)]
        written_tokens: u64,
    },
    #[n(37)]
    ConversationStarted {
        #[n(1)]
        device: crate::model::ClientDevice,
    },
    #[n(38)]
    Unknown,
    #[n(39)]
    Command(#[n(1)] Box<super::Command>),
    #[n(40)]
    PromptUnconfirmed {
        #[n(1)]
        prompt: Seq,
        #[n(2)]
        withdrawn: bool,
    },
}
