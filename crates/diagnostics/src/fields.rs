//! Closed vocabularies for the projection of ordinary session events.

use protocol::capability::calls::CallKind;
use protocol::event::CompactedBy;
use protocol::event::diagnostic::LoginSource;

macro_rules! choices {
    ($($name:ident { $($item:ident => $key:literal),+ })+) => {$(
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum $name {
            $($item,)+
            #[default]
            Unknown,
        }

        impl $name {
            pub(crate) fn key(self) -> &'static str {
                match self {
                    $(Self::$item => $key,)+
                    Self::Unknown => "unknown",
                }
            }
        }
    )+}
}

choices! {
    Sender {
        Person => "person",
        Session => "session",
        Follow => "follow",
        FreshContext => "fresh_context",
        QuestionReply => "question_reply",
        ProposalResponse => "proposal_response"
    }
    Approval {
        Call => "call",
        Questions => "questions",
        Plan => "plan",
        Network => "network",
        Access => "access",
        Server => "server"
    }
    Resolution {
        Allowed => "allowed",
        Denied => "denied",
        Answered => "answered",
        ApprovedPlan => "approved_plan",
        KeptPlanning => "kept_planning",
        Granted => "granted",
        Responded => "responded",
        Cancelled => "cancelled"
    }
    CoverageLevel {
        Complete => "complete",
        Partial => "partial",
        Unsupported => "unsupported",
        NotApplicable => "not_applicable"
    }
    CommandEnd {
        Exited => "exited",
        TimedOut => "timed_out",
        Stopped => "stopped",
        Backgrounded => "backgrounded"
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    pub helper: CoverageLevel,
    pub delivery: CoverageLevel,
    pub replacement: CoverageLevel,
    pub model_requests: CoverageLevel,
    pub replay: CoverageLevel,
}

/// What the recorded login and the adapter's claims establish at launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Launch {
    pub source: LoginSource,
    pub expires_at_ms: Option<i64>,
    pub refresh_interval_ms: Option<u64>,
    pub coverage: Coverage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub ended: CommandEnd,
    pub exit_code: Option<i32>,
    pub took_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Call { index: usize, class: CallKind },
    Result { index: usize, is_error: bool, denied: bool, command: Option<Command> },
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compaction {
    Compacted { by: CompactedBy, before_tokens: Option<u64>, after_tokens: Option<u64>, took_ms: Option<u64> },
    Failed,
    Unknown,
}
