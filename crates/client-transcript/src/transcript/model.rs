use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use client_core::follows::Subject;
use client_core::records::Snapshot;
use client_core::session_log::{Changes, RecordedApprovals, SessionLog};
use client_core::tool_servers::ToolServerNames;
use client_ui::LiveChip;
use gpui_kit::SharedString;
use protocol::model::{
    AttachmentId, MessageId, Proposal, ProposalId, ReplyHeard, RevisionNumber, RunId, Seq, Subagent, SubagentId,
    ToolUseId,
};

use super::record::AtWork;
use crate::TranscriptList;
use crate::attachments::Loaded;
use crate::find::FindLook;
use crate::folds::Folds;
use crate::rows::repeated::Groups;

pub(crate) struct Model {
    /// `None` until the hub has described it, and for a kind it doesn't describe or this build can't name.
    pub agent: Option<SharedString>,
    pub claims: Option<protocol::model::RunCapabilities>,
    /// What the agent's kind can do, unless the run says otherwise. `None` as for `agent`.
    pub kind_claims: Option<protocol::capability::Capabilities>,
    pub folds: Folds,
    pub diagnostics: Option<crate::diagnostics::Timeline>,
    pub(crate) outputs: crate::rows::Outputs,
    pub groups: Groups,
    /// From the first time a row drew each.
    pub pictures: HashMap<AttachmentId, Loaded>,
    pub at_work: AtWork,
    /// As [`crate::rows::retry_at`] says, as of the last look.
    pub retry_at: Option<Seq>,
    /// A fresh retry has no local outgoing prompt. Hide the pressed card's controls until the hub records it.
    pub retrying_fresh: Option<Seq>,
    /// This connection refused the fresh retry method as unsupported.
    pub fresh_unavailable: bool,
    pub approvals: RecordedApprovals,
    /// None until the hub has sent them.
    pub subagents: SubagentRecords,
    /// The row of each subagent's call, so the row is measured again when its record changes. A call's row is measured
    /// only once it's been drawn, so one that isn't here needs nothing.
    pub subagent_rows: RefCell<HashMap<ToolUseId, Seq>>,
    /// Each proposal is shared with client-core's snapshot, as subagents' records are.
    pub(crate) proposals: HashMap<ToolUseId, ProposalCall>,
    pub questions: super::chat_questions::ChatQuestions,
    pub proposals_by_id: HashMap<ProposalId, Arc<Proposal>>,
    /// Shared with client-core's snapshot. A reply that isn't here was heard to its end, or wasn't read out, or hasn't
    /// ended.
    pub heard: HashMap<MessageId, Arc<ReplyHeard>>,
    pub(crate) tool_servers: ToolServerNames,
    pub(crate) records: Snapshot,
    /// Rows with live names and marks need measuring again only when their particular chip changes.
    pub(crate) chips_drawn: RefCell<DrawnChips>,
    pub(crate) starts: HashMap<ToolUseId, super::Directed>,
    /// In the subagent tab, the one subagent it shows.
    pub alone: Option<SubagentId>,
    pub find: Rc<FindLook>,
}

// One event may carry several message calls to different chats.
type DrawnChips = HashMap<(Seq, Subject), Option<LiveChip>>;

impl Model {
    /// A page can leave memory without a row changing. Rebuild when the loaded history changes under us.
    pub(crate) fn update_rows(
        &mut self,
        before: &SessionLog,
        log: &SessionLog,
        changes: &Changes,
        list: &TranscriptList,
    ) {
        let first = before.row_count();
        let added = log.row_count().saturating_sub(first);
        let from = if changes.rows.as_ref().is_some_and(|rows| rows.start < first)
            || log.loaded_events() != before.loaded_events() + added
        {
            0
        } else if added > 0 {
            first
        } else {
            return;
        };
        self.regroup(log, from, list);
        if let Some(timeline) = &mut self.diagnostics {
            timeline.update(log, from);
        }
    }

    /// Taken as so until its claims are known, as from a hub from before runs claimed, which only Claude's ran under.
    pub(crate) fn records_subagents(&self) -> bool {
        self.claims.as_ref().is_none_or(|run| run.claims.background.subagents.is_some())
    }

    pub(crate) fn claims_of(&self, run: Option<RunId>) -> Option<&protocol::capability::Capabilities> {
        client_core::claims_of_the_asker(self.claims.as_ref(), run, self.kind_claims.as_ref())
    }

    pub(crate) fn live_chip(&self, seq: Seq, subject: &Subject) -> Option<LiveChip> {
        let chip = LiveChip::of_subject(&self.records, subject);
        if subject.is_live() {
            self.chips_drawn.borrow_mut().insert((seq, subject.clone()), chip.clone());
        }
        chip
    }

    pub(super) fn with(at_work: AtWork) -> Self {
        Model {
            agent: None,
            claims: None,
            kind_claims: None,
            folds: Folds::default(),
            diagnostics: None,
            outputs: crate::rows::Outputs::default(),
            groups: Groups::default(),
            pictures: HashMap::new(),
            at_work,
            retry_at: None,
            retrying_fresh: None,
            fresh_unavailable: false,
            approvals: RecordedApprovals::default(),
            subagents: SubagentRecords::default(),
            subagent_rows: RefCell::default(),
            proposals: HashMap::new(),
            questions: super::chat_questions::ChatQuestions::default(),
            proposals_by_id: HashMap::new(),
            heard: HashMap::new(),
            tool_servers: ToolServerNames::default(),
            records: Snapshot::default(),
            chips_drawn: RefCell::default(),
            starts: HashMap::new(),
            alone: None,
            find: Rc::default(),
        }
    }
}

/// Each is shared with client-core's snapshot, since every frame's rows take the records of the calls they draw, and
/// one can hold a call's whole input, such as all of a file it wrote.
#[derive(Clone, Default)]
pub(crate) struct SubagentRecords {
    by_id: HashMap<SubagentId, Arc<Subagent>>,
    started_by: HashMap<ToolUseId, SubagentId>,
}

impl SubagentRecords {
    pub(crate) fn get(&self, subagent: &SubagentId) -> Option<&Arc<Subagent>> {
        self.by_id.get(subagent)
    }

    /// `None` where it says neither, or hasn't come.
    pub(crate) fn called(&self, subagent: &SubagentId) -> Option<String> {
        let record = self.get(subagent)?;
        let said = [&record.description, &record.kind].into_iter().flatten().map(|words| words.trim());
        said.into_iter().find(|words| !words.is_empty()).map(str::to_string)
    }

    pub(crate) fn started_by(&self, call: &ToolUseId) -> Option<&Arc<Subagent>> {
        self.by_id.get(self.started_by.get(call)?)
    }

    /// The subagent `call` started, as its call names it until its record has come.
    pub(crate) fn subagent_started_by(&self, call: &ToolUseId) -> SubagentId {
        self.started_by.get(call).cloned().unwrap_or_else(|| SubagentId::of_call(call))
    }

    pub(crate) fn insert(&mut self, record: Arc<Subagent>) {
        let id = record.id.clone();
        self.started_by.insert(record.call.clone(), id.clone());
        self.by_id.insert(id, record);
    }
}

#[cfg(test)]
impl Default for Model {
    fn default() -> Self {
        Model::with(AtWork::default())
    }
}

#[derive(Clone)]
pub(crate) struct ProposalCall {
    pub(crate) proposal: Arc<Proposal>,
    pub(crate) did: Did,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Did {
    Wrote(RevisionNumber),
    Withdrew,
}
