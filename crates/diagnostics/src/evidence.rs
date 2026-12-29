//! Fold evidence in recording order before filtering. Retain the last failure across
//! restarts without retaining the discussion, tool output or even the other markers.

use std::collections::BTreeMap;

use protocol::event::TurnOutcome;
use protocol::event::diagnostic::{Completion, LoginExpiry, Report};
use protocol::model::{RunId, Seq};

use super::{Fact, LoginHistory};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub seq: Seq,
    pub run: Option<RunId>,
    pub at_ms: i64,
    pub timing: Option<protocol::event::EventTiming>,
    pub subagent: bool,
    pub fact: Fact,
    pub derived: Option<LoginExpiry>,
}

impl Entry {
    pub fn new(seq: Seq, run: Option<RunId>, at_ms: i64, fact: Fact) -> Self {
        Self { seq, run, at_ms, fact, timing: None, subagent: false, derived: None }
    }
}

#[derive(Debug)]
pub struct Failure {
    pub entry: Entry,
    pub previous_failure_seq: Option<Seq>,
    pub next_success_seq: Option<Seq>,
}

#[derive(Default)]
pub struct History {
    runs: BTreeMap<RunId, LoginHistory>,
    failure: Option<Failure>,
    through: Seq,
    delivery: Option<Entry>,
    last_turn: Option<Entry>,
    chat_title: Option<Entry>,
    workspace_title: Option<Entry>,
    started: Option<Entry>,
    exited: Option<Entry>,
}

impl History {
    pub fn started(&self) -> Option<&Entry> {
        self.started.as_ref()
    }

    pub fn exited(&self) -> Option<&Entry> {
        self.exited.as_ref()
    }

    pub fn last_turn(&self) -> Option<&Entry> {
        self.last_turn.as_ref()
    }

    pub fn chat_title(&self) -> Option<&Entry> {
        self.chat_title.as_ref()
    }

    pub fn workspace_title(&self) -> Option<&Entry> {
        self.workspace_title.as_ref()
    }

    pub fn delivery(&self) -> Option<&Entry> {
        self.delivery.as_ref()
    }

    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref()
    }

    pub fn login(&self, run: RunId) -> Option<&LoginHistory> {
        self.runs.get(&run)
    }

    /// A worker can report a lost observation without inventing a reason for it.
    pub fn gap(&mut self, run: RunId) {
        self.runs.entry(run).or_default().gap();
    }

    /// One history per chat. Replaying an acknowledged sequence cannot count it twice.
    pub fn record(&mut self, mut entry: Entry) -> Option<Entry> {
        if entry.seq <= self.through {
            return None;
        }
        self.through = entry.seq;
        entry.derived = None;
        if let Some(run) = entry.run
            && !entry.subagent
        {
            let login = self.runs.entry(run).or_default();
            login.record(&entry);
            if matches!(entry.fact, Fact::RequestFailed { .. }) {
                entry.derived = login.comparison(&entry);
            }
        }
        if !entry.subagent {
            self.note(&entry);
            if entry.fact.is_failure() {
                self.failure = Some(Failure {
                    previous_failure_seq: self.failure.as_ref().map(|f| f.entry.seq),
                    entry: entry.clone(),
                    next_success_seq: None,
                });
            } else if matches!(
                entry.fact,
                Fact::TurnEnded { outcome: TurnOutcome::Success, only_compacted: false, request_failed: false, .. }
            ) && !entry.timing.is_some_and(|time| time.replayed)
                && self.started.as_ref().is_none_or(|start| entry.run.is_none() || start.run == entry.run)
                && let Some(failure) = &mut self.failure
            {
                failure.next_success_seq.get_or_insert(entry.seq);
            }
        }
        Some(entry)
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only delivery, title checks, the last turn and run boundaries are summarized"
    )]
    fn note(&mut self, entry: &Entry) {
        let slot = match &entry.fact {
            Fact::UserPrompt { .. }
            | Fact::PromptTaken { .. }
            | Fact::PromptDropped { .. }
            | Fact::PromptUnconfirmed { .. }
            | Fact::Report(Report::PromptDispatched { .. }) => &mut self.delivery,
            Fact::TurnEnded { .. } => &mut self.last_turn,
            Fact::ChatTitleChecked { .. } => &mut self.chat_title,
            Fact::WorkspaceTitleChecked { .. } => &mut self.workspace_title,
            Fact::AgentStarted { .. } => &mut self.started,
            Fact::AgentExited { .. } => &mut self.exited,
            _ => return,
        };
        *slot = Some(entry.clone());
    }
}

impl Fact {
    /// A failed request already explains the failed turn immediately following it.
    fn is_failure(&self) -> bool {
        matches!(
            self,
            Self::RequestFailed { .. }
                | Self::AgentExited { reason: protocol::event::ExitReason::StartFailed, .. }
                | Self::Report(
                    Report::CredentialFailed { .. }
                        | Report::HelperCompleted { result: Completion::Failed | Completion::TimedOut, .. }
                        | Report::ResourceFault { .. }
                )
                | Self::TurnEnded { outcome: TurnOutcome::Error, request_failed: false, .. }
        )
    }
}
