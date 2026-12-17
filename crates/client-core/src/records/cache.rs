use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::Arc;

use protocol::client::listed::{ProposalListing, ReferenceObservations, SessionRecords, WorkspaceObservations};
use protocol::client::{HubNotice, ObservationNotice, RecordNotice};
use protocol::model::{
    Level, Observation, OpenQuestion, Proposal, ProposalId, Record, RecordKey, Records, ReplyHeard, Rev, SessionId,
    Subagent,
};

use super::by_revision::ByRevision;
use super::of_session::BySession;
use super::snapshot::{Listed, ObservationsListed, Snapshot};
use crate::Agents;

#[derive(Debug, Default)]
pub struct HubRecords {
    pub(super) records: ByRevision<Record>,
    /// A late reply, list or notice must not enter the copy carried onto a different connection.
    pub(crate) origin: std::sync::Weak<()>,
    /// Waiting for a write must leave the view's change signal for the view.
    pub(crate) applied: Arc<parking_lot::Condvar>,
    /// A workspace whose level was listed since it was last let go of holds what the hub keeps, rather than nothing
    /// the hub sends.
    pub(super) observations: ByRevision<Observation>,
    pub(super) subagents: BySession<Subagent>,
    pub(super) proposals: BySession<Proposal>,
    pub(super) open_questions: BySession<OpenQuestion>,
    pub(super) replies_heard: BySession<ReplyHeard>,
    pub(super) taken: Taken,
    /// Made when a view next looks after a change.
    pub(super) shown: OnceCell<Arc<Listed>>,
    pub(super) shown_observations: OnceCell<Arc<ObservationsListed>>,
    proposal_listings: ByRevision<ProposalListing>,
    shown_proposals: OnceCell<Arc<HashMap<ProposalId, Arc<ProposalListing>>>>,
    pub(super) agents: Arc<Agents>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Kept<T> {
    pub(super) copy: T,
    pub(super) taken: Taken,
}

/// A count of the copies taken in before it. A record's revision can't order copies, since a hub whose revisions
/// started again gives a newer copy an older one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Taken(pub(super) u64);

impl Taken {
    pub(super) fn next(&mut self) -> Taken {
        self.0 += 1;
        *self
    }
}

impl HubRecords {
    pub(crate) fn covers(&self, key: &RecordKey, revision: Rev) -> bool {
        self.records.covers(key, revision)
    }

    /// A record or a hub-level observation missing from the list is gone, unless the copy held is newer than the list.
    pub fn apply_list(&mut self, mut list: Records) -> bool {
        let at = list.rev;
        let observations = std::mem::take(&mut list.observations);
        let records = self.records.apply_list(&Level::Hub, at, list.into_records(), &mut self.taken);
        let observed = self.observations.apply_list(&Level::Hub, at, observations, &mut self.taken);
        if records {
            self.shown.take();
        }
        if observed {
            self.shown_observations.take();
        }
        self.applied.notify_all();
        records || observed
    }

    /// `Resync` changes nothing here, since it asks for a new list.
    pub fn apply_notice(&mut self, notice: HubNotice) -> bool {
        let notice = match RecordNotice::try_from(notice) {
            Ok(RecordNotice::Copy(record)) => return self.apply_record(record),
            Ok(RecordNotice::Removed { record, rev }) => return self.remove(&record, rev),
            Err(notice) => notice,
        };
        let observed = match ObservationNotice::try_from(notice) {
            Ok(ObservationNotice::Copy(observation)) => self.observations.apply(observation, &mut self.taken),
            Ok(ObservationNotice::Removed { observation, rev }) => {
                self.observations.remove(&observation, rev, &mut self.taken)
            }
            Err(_) => false,
        };
        if observed {
            self.shown_observations.take();
        }
        observed
    }

    pub fn apply_record(&mut self, record: Record) -> bool {
        match record {
            // Kept apart, since they're kept only for the sessions a view shows, and a list of everything says nothing
            // of them.
            Record::Subagent(subagent) => self.subagents.apply(subagent),
            Record::Proposal(proposal) => self.proposals.apply(proposal),
            Record::OpenQuestion(q) => self.open_questions.apply(q),
            Record::ReplyHeard(heard) => self.replies_heard.apply(heard),
            listed @ (Record::Project(_)
            | Record::Provider(_)
            | Record::Repository(_)
            | Record::Workspace(_)
            | Record::Session(_)
            | Record::Comment(_)
            | Record::HubSettings(_)
            | Record::HubUpdate(_)
            | Record::Account(_)
            | Record::NewWorkspaceDraft(_)
            | Record::GithubAccount(_)
            | Record::GithubSignIn(_)
            | Record::GithubApp(_)
            | Record::ToolServer(_)
            | Record::Terminal(_)
            | Record::ModelList(_)) => self.apply_listed(listed),
        }
    }

    fn apply_listed(&mut self, record: Record) -> bool {
        let changed = self.records.apply(record, &mut self.taken);
        self.applied.notify_all();
        if changed {
            self.shown.take();
        }
        changed
    }

    pub(super) fn remove(&mut self, key: &RecordKey, rev: Rev) -> bool {
        match key {
            RecordKey::Subagent { session_id, subagent } => self.subagents.remove(session_id, subagent.clone(), rev),
            RecordKey::OpenQuestion { session_id, question_id } => {
                self.open_questions.remove(session_id, question_id.clone(), rev)
            }
            RecordKey::ReplyHeard { session_id, message } => {
                self.replies_heard.remove(session_id, message.clone(), rev)
            }
            // It names no session, so no level's subscription is sent it, as `HubNotice::level` says.
            RecordKey::Proposal { .. } => false,
            listed @ (RecordKey::Project { .. }
            | RecordKey::Repository { .. }
            | RecordKey::Workspace { .. }
            | RecordKey::Session { .. }
            | RecordKey::Comment { .. }
            | RecordKey::HubSettings
            | RecordKey::NewWorkspaceDraft
            | RecordKey::Account { .. }
            | RecordKey::GithubAccount { .. }
            | RecordKey::GithubSignIn { .. }
            | RecordKey::GithubApp { .. }
            | RecordKey::ToolServer { .. }
            | RecordKey::Terminal { .. }
            | RecordKey::Provider { .. }
            | RecordKey::ModelList(_)
            | RecordKey::HubUpdate
            | RecordKey::Unknown) => {
                let changed = self.records.remove(listed, rev, &mut self.taken);
                self.applied.notify_all();
                if changed {
                    self.shown.take();
                }
                changed
            }
        }
    }

    /// It's made once for each change, however many views ask for it.
    pub fn snapshot(&self) -> Snapshot {
        let records = self
            .shown
            .get_or_init(|| Arc::new(Listed::of(self.records.held.values().map(|held| (&*held.copy, held.taken)))));
        let observations = self.shown_observations.get_or_init(|| {
            let held = self.observations.held.values().map(|held| (held.copy.clone(), held.taken));
            let workspaces_listed = self.observations.levels_listed().filter_map(|level| match level {
                Level::Workspace { id } => Some(id.clone()),
                Level::Hub
                | Level::Session { .. }
                | Level::Terminal { .. }
                | Level::Proposal { .. }
                | Level::Reference { .. }
                | Level::Unknown => None,
            });
            Arc::new(ObservationsListed::of(held, workspaces_listed.collect()))
        });
        Snapshot {
            records: records.clone(),
            observations: observations.clone(),
            subagents: self.subagents.listed(),
            proposals: self.proposals.listed(),
            open_questions: self.open_questions.listed(),
            replies_heard: self.replies_heard.listed(),
            agents: self.agents.clone(),
            proposal_listings: self
                .shown_proposals
                .get_or_init(|| {
                    Arc::new(
                        self.proposal_listings.held.iter().map(|(id, kept)| (id.clone(), kept.copy.clone())).collect(),
                    )
                })
                .clone(),
        }
    }

    /// One more follower of `session`, whose records are kept while any follows it.
    pub(crate) fn want_session(&mut self, session: &SessionId) {
        self.subagents.want(session.clone());
        self.proposals.want(session.clone());
        self.open_questions.want(session.clone());
        self.replies_heard.want(session.clone());
    }

    /// One follower fewer. Its records and observations go once nothing follows it, since they reach a client only
    /// while it follows the session.
    pub(crate) fn forget_session(&mut self, session: &SessionId) -> bool {
        let subagents = self.subagents.forget(session);
        let proposals = self.proposals.forget(session);
        let heard = self.replies_heard.forget(session);
        let observed = !self.subagents.follows(session) && self.let_go_of(&Level::Session { id: session.clone() });
        self.open_questions.forget(session) || heard || subagents || proposals || observed
    }

    pub(crate) fn apply_session_list(&mut self, listed: SessionRecords) -> bool {
        let SessionRecords { session_id, subagents, proposals, open_questions, replies_heard, observations, rev } =
            listed;
        let observed = self.subagents.follows(&session_id)
            && self.observations.apply_list(
                &Level::Session { id: session_id.clone() },
                rev,
                observations,
                &mut self.taken,
            );
        if observed {
            self.shown_observations.take();
        }
        let subagents = self.subagents.apply_list(&session_id, subagents, rev);
        let proposals = self.proposals.apply_list(&session_id, proposals, rev);
        let questions = self.open_questions.apply_list(&session_id, open_questions, rev);
        self.replies_heard.apply_list(&session_id, replies_heard, rev)
            || questions
            || subagents
            || proposals
            || observed
    }

    /// Lets go of the observations held only through `level`, since nothing tells the client of them once it stops
    /// following it.
    pub(crate) fn let_go_of(&mut self, level: &Level) -> bool {
        if matches!(level, Level::Proposal { .. }) {
            let changed = self.proposal_listings.let_go(level);
            if changed {
                self.shown_proposals.take();
            }
            return changed;
        }
        let changed = self.observations.let_go(level);
        if changed {
            self.shown_observations.take();
        }
        changed
    }

    /// The first list of a workspace always changes something, since views then read that the hub sends its level.
    pub(crate) fn apply_workspace_list(&mut self, listed: WorkspaceObservations) -> bool {
        let WorkspaceObservations { workspace_id, observations, rev } = listed;
        let level = Level::Workspace { id: workspace_id };
        let changed = self.observations.apply_list(&level, rev, observations, &mut self.taken);
        if changed {
            self.shown_observations.take();
        }
        changed
    }

    pub(crate) fn apply_proposal_listing(&mut self, listed: ProposalListing) -> bool {
        let level = Level::Proposal { id: listed.id.clone() };
        let changed = self.proposal_listings.apply_list(&level, listed.rev, [listed], &mut self.taken);
        if changed {
            self.shown_proposals.take();
        }
        changed
    }

    pub(crate) fn apply_reference_list(&mut self, listed: ReferenceObservations) -> bool {
        let ReferenceObservations { reference, observations, rev } = listed;
        let level = Level::Reference { reference };
        let changed = self.observations.apply_list(&level, rev, observations, &mut self.taken);
        if changed {
            self.shown_observations.take();
        }
        changed
    }

    /// After this, the first list of each level replaces what's held of it whatever the revisions, so a hub whose
    /// revisions started again is shown as soon as it lists them.
    pub(crate) fn connected_again(&mut self) {
        self.applied.notify_all();
        self.records.connected_again(&mut self.taken);
        self.observations.connected_again(&mut self.taken);
        self.subagents.connected_again();
        self.proposals.connected_again();
        self.proposal_listings.connected_again(&mut self.taken);
        self.open_questions.connected_again();
        self.replies_heard.connected_again();
    }

    pub(crate) fn set_agents(&mut self, agents: Agents) -> bool {
        let changed = agents != *self.agents;
        if changed {
            self.agents = Arc::new(agents);
        }
        changed
    }
}
