//! A check belongs to the chat that triggered it. A workspace check can read several
//! chats, so only the counts, never another chat's text, belong in its event.
use serde::{Deserialize, Serialize};

use super::diagnostic::choices;
use crate::model::{AgentKind, Seq, Title, TitleSource};
use crate::prompt::ModelSelection;

choices! {
    Outcome { 1 Kept => "kept", 2 Changed => "changed", 3 Skipped => "skipped", 4 Failed => "failed", 5 Superseded => "superseded", 6 Supplied => "supplied" }
    Reason {
        1 Manual => "manual", 2 NoModel => "no_model", 3 NoExchange => "no_exchange",
        4 InvalidReply => "invalid_reply", 5 TimedOut => "timed_out", 6 RequestFailed => "request_failed",
        7 NewPrompt => "new_prompt", 8 NewTurn => "new_turn", 9 AgentChanged => "agent_changed",
        10 TitleChanged => "title_changed", 11 Disabled => "disabled", 12 Unavailable => "unavailable",
        13 InputsChanged => "inputs_changed", 14 Busy => "busy"
    }
    Transition { 1 Same => "same", 2 Refine => "refine", 3 New => "new", 4 Resume1 => "resume_1", 5 Resume2 => "resume_2" }
}

#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleContext {
    #[n(1)]
    pub goal: Option<String>,
    #[n(2)]
    pub focus: Option<String>,
    #[n(3)]
    pub responsibility: Option<String>,
    #[n(4)]
    pub earlier_goals: Vec<String>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    #[n(1)]
    pub outcome: Outcome,
    #[n(2)]
    pub reason: Option<Reason>,
    #[n(3)]
    pub selection: Option<ModelSelection>,
    #[n(4)]
    pub duration_ms: u64,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatTitleCheck {
    #[n(1)]
    pub check: Check,
    #[n(2)]
    pub agent: AgentKind,
    /// None for a check from the opening prompt, before a turn has ended.
    #[n(3)]
    pub turn_seq: Option<Seq>,
    /// The turn endings whose excerpts went into the request, oldest first.
    #[n(4)]
    pub input_turn_seqs: Vec<Seq>,
    /// The chat title check whose accepted summary went into this request, if recorded.
    #[n(5)]
    pub prior_summary_seq: Option<Seq>,
    #[n(6)]
    #[serde(deserialize_with = "Title::deserialize_optional")]
    pub previous_title: Option<Title>,
    #[n(7)]
    #[serde(deserialize_with = "Title::deserialize_optional")]
    pub proposed_title: Option<Title>,
    #[n(8)]
    pub transition: Option<Transition>,
    /// The accepted summary, even if the title stayed the same.
    #[n(9)]
    pub context: Option<TitleContext>,
    #[n(10)]
    pub previous_source: TitleSource,
    #[n(11)]
    pub workspace_named: bool,
    #[n(12)]
    pub issue_headline_included: bool,
}

impl ChatTitleCheck {
    /// Start with the facts known even if no model is available.
    pub fn new(agent: AgentKind, previous_source: TitleSource, turn_seq: Option<Seq>) -> Self {
        Self {
            check: Check { outcome: Outcome::Unknown, reason: None, selection: None, duration_ms: 0 },
            agent,
            turn_seq,
            input_turn_seqs: Vec::new(),
            prior_summary_seq: None,
            previous_title: None,
            proposed_title: None,
            transition: None,
            context: None,
            previous_source,
            workspace_named: false,
            issue_headline_included: false,
        }
    }

    /// A title supplied at startup takes the place of the first model call.
    pub fn supplied(agent: AgentKind, title: Title, workspace_named: bool) -> Self {
        let mut event = Self::new(agent, TitleSource::FirstLine, None);
        event.check.outcome = Outcome::Supplied;
        event.proposed_title = Some(title);
        event.workspace_named = workspace_named;
        event
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceTitleCheck {
    #[n(1)]
    pub check: Check,
    #[n(2)]
    pub changed_titles: u64,
    #[n(3)]
    pub chats: Option<u64>,
    #[n(4)]
    pub summaries: Option<u64>,
}
