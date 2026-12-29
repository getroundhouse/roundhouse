//! The catalog accepts only reviewed fields. Neither arbitrary text nor a raw session
//! event implements Field. Both readers see typed times and the original slice of blocks.

use protocol::capability::approvals::{ApprovalMode, Beyond, Sandbox, Unasked};
use protocol::capability::calls::CallKind;
use protocol::capability::setup::ServerState;
use protocol::event::diagnostic::{
    Completion, Initiator, LoginError, LoginSource, QueueChange, Renewal, ResourceFault, Route, Scope, Stage, Stop,
};
use protocol::event::titles::{Outcome, Reason, Transition};
use protocol::event::{
    Again, AgentRunState, CompactedBy, ExitReason, FailureKind, TaskChange, TaskOutcome, TokenUsage, TurnOutcome,
};
use protocol::model::{AgentKind, Seq};

use super::{
    Approval, Block, Command, CommandEnd, Compaction, Coverage, CoverageLevel, Launch, Resolution, Sender, SettingId,
};

pub type Attributes<'a> = Vec<(&'static str, Attribute<'a>)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attribute<'a> {
    Flag(bool),
    Count(u64),
    Index(usize),
    Code(i32),
    Time(i64),
    Choice(&'static str),
    Setting(&'a SettingId),
    Turns(&'a [Seq]),
    Group(Group<'a>),
    Blocks(&'a [Block]),
}

pub(super) trait Field {
    fn attribute(&self) -> Option<Attribute<'_>>;
}

impl<T: Field> Field for Option<T> {
    fn attribute(&self) -> Option<Attribute<'_>> {
        self.as_ref().and_then(Field::attribute)
    }
}

macro_rules! attributes {
    () => { Vec::new() };
    (@one expires_at_ms $value:expr) => { $value.map(|ms| ("expires_at", $crate::Attribute::Time(ms))) };
    (@one resets_at_ms $value:expr) => { $value.map(|ms| ("resets_at", $crate::Attribute::Time(ms))) };
    (@one $key:ident $value:expr) => {
        $crate::attributes::Field::attribute($value).map(|v| (stringify!($key), v))
    };
    ($($field:ident),+) => {
        [$(attributes!(@one $field $field)),+].into_iter().flatten().collect::<Attributes<'_>>()
    };
}
pub(super) use attributes;

macro_rules! fields {
    ($($ty:ty, $value:ident => $attr:expr;)*) => {$(
        impl Field for $ty {
            fn attribute(&self) -> Option<Attribute<'_>> {
                let $value = self;
                Some($attr)
            }
        }
    )*}
}

fields! {
    bool, v => Attribute::Flag(*v);
    u16, v => Attribute::Count(u64::from(*v));
    u32, v => Attribute::Count(u64::from(*v));
    u64, v => Attribute::Count(*v);
    usize, v => Attribute::Index(*v);
    AgentKind, v => Attribute::Choice(v.as_str());
    Seq, v => Attribute::Count(v.get());
    i32, v => Attribute::Code(*v);
    SettingId, v => Attribute::Setting(v);
    Vec<Seq>, v => Attribute::Turns(v);
    Vec<Block>, v => Attribute::Blocks(v);
}

macro_rules! choices {
    ($($ty:ty),+) => {
        fields! { $($ty, v => Attribute::Choice(v.key());)+ }
    }
}

choices! {
    Outcome, Reason, Transition, Approval, CommandEnd, Completion, CoverageLevel, Initiator, LoginError, LoginSource, QueueChange,
    Renewal, Resolution, ResourceFault, Route, Scope, Sender, Stage, Stop
}

macro_rules! groups {
    ($($ty:ident),+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Group<'a> { $($ty(&'a $ty),)+ }

        fields! { $($ty, v => Attribute::Group(Group::$ty(v));)+ }
    }
}

groups! { Launch, Coverage, ApprovalMode, Again, TokenUsage, Command, Compaction }

impl<'a> Group<'a> {
    pub fn attributes(self) -> Attributes<'a> {
        match self {
            Self::Launch(Launch { source, expires_at_ms, refresh_interval_ms, coverage }) => {
                attributes!(source, expires_at_ms, refresh_interval_ms, coverage)
            }
            Self::Coverage(Coverage { helper, delivery, replacement, model_requests, replay }) => {
                attributes!(helper, delivery, replacement, model_requests, replay)
            }
            Self::ApprovalMode(ApprovalMode { unasked, beyond, sandbox, plan }) => {
                let mut fields = attributes!(unasked, beyond, sandbox);
                if *plan {
                    fields.push(("plan", Attribute::Flag(true)));
                }
                fields
            }
            Self::Again(Again { previous, times }) => attributes!(previous, times),
            Self::TokenUsage(TokenUsage { input_tokens, output_tokens, cache_read_tokens, cache_write_tokens }) => {
                attributes!(input_tokens, output_tokens, cache_read_tokens, cache_write_tokens)
            }
            Self::Command(Command { ended, exit_code, took_ms }) => attributes!(ended, exit_code, took_ms),
            Self::Compaction(Compaction::Compacted { by, before_tokens, after_tokens, took_ms }) => {
                let mut fields = attributes!(by, before_tokens, after_tokens, took_ms);
                fields.push(("result", Attribute::Choice("compacted")));
                fields
            }
            Self::Compaction(Compaction::Failed) => vec![("result", Attribute::Choice("failed"))],
            Self::Compaction(Compaction::Unknown) => vec![("result", Attribute::Choice("unknown"))],
        }
    }
}

impl Block {
    pub fn attributes(&self) -> Attributes<'_> {
        let (kind, mut fields) = match self {
            Self::Call { index, class } => ("call", attributes!(index, class)),
            Self::Result { index, is_error, denied, command } => {
                ("result", attributes!(index, is_error, denied, command))
            }
            Self::Unknown => ("unknown", Vec::new()),
        };
        fields.push(("kind", Attribute::Choice(kind)));
        fields
    }
}

// Keep the public spelling independent of Debug and of changes to stored events.
macro_rules! labels {
    ($($ty:ident { $($item:ident => $key:literal),+ })+) => {
        fields! {
            $($ty, v => Attribute::Choice(match v { $($ty::$item => $key,)+ });)+
        }
    }
}

labels! {
    AgentRunState {
        Idle => "idle",
        Running => "running",
        RequiresAction => "requires_action",
        Unknown => "unknown"
    }
    CompactedBy { Asked => "asked", Agent => "agent", Unknown => "unknown" }
    TaskOutcome { Finished => "finished", Failed => "failed", Stopped => "stopped", Unknown => "unknown" }
    TurnOutcome { Success => "success", Cancelled => "cancelled", Error => "error", Unknown => "unknown" }
    ExitReason {
        Requested => "requested",
        Unexpected => "unexpected",
        WorkerLost => "worker_lost",
        HubRestart => "hub_restart",
        StartFailed => "start_failed",
        Unknown => "unknown"
    }
    FailureKind {
        Limit => "limit",
        SignIn => "sign_in",
        Account => "account",
        Overloaded => "overloaded",
        ServerError => "server_error",
        Refused => "refused",
        UnsupportedInput => "unsupported_input",
        Unknown => "unknown"
    }
    TaskChange {
        Started => "started",
        Progressed => "progressed",
        Updated => "updated",
        Ended => "ended",
        Unknown => "unknown"
    }
    Unasked { Reads => "reads", Edits => "edits", Everything => "everything", Unknown => "unknown" }
    Beyond {
        Asks => "asks",
        Refused => "refused",
        Classifier => "classifier",
        Reviewer => "reviewer",
        Unknown => "unknown"
    }
    Sandbox { ReadOnly => "read_only", Worktree => "worktree", Unknown => "unknown" }
    CallKind {
        Command => "command",
        WriteInput => "write_input",
        Read => "read",
        Write => "write",
        Edit => "edit",
        Patch => "patch",
        NotebookEdit => "notebook_edit",
        Search => "search",
        FindFiles => "find_files",
        Fetch => "fetch",
        WebSearch => "web_search",
        FindInPage => "find_in_page",
        Todos => "todos",
        Subagent => "subagent",
        MessageSubagent => "message_subagent",
        WaitForSubagents => "wait_for_subagents",
        StopSubagent => "stop_subagent",
        ViewImage => "view_image",
        GenerateImage => "generate_image",
        Skill => "skill",
        Lsp => "lsp",
        Advisor => "advisor",
        Sleep => "sleep",
        Monitor => "monitor",
        Schedule => "schedule",
        Workflow => "workflow",
        Questions => "questions",
        Plan => "plan",
        Mcp => "mcp",
        Other => "other",
        Unknown => "unknown"
    }
    ServerState {
        Starting => "starting",
        Connected => "connected",
        NeedsSignIn => "needs_sign_in",
        Failed => "failed",
        Disabled => "disabled",
        Unknown => "unknown"
    }
}
