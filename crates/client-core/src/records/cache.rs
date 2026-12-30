use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::{Arc, Weak};

use protocol::client::chat_references::Reference;
use protocol::client::listed::{ProposalListing, ReferenceObservations};
use protocol::client::{HubNotice, ObservationNotice, RecordNotice, related_records};
use protocol::model::{
    ChatId, Level, Observation, OpenQuestion, Proposal, ProposalId, Record, RecordKey, Records, ReplyHeard, Rev,
    Subagent,
};

use super::by_revision::ByRevision;
use super::of_chat::ByChat;
use super::snapshot::{Listed, ObservationsListed, Snapshot};
use super::workspaces::{Details, Directory, Terminals, WorkspaceErrors};
use crate::Agents;

#[derive(Debug, Default)]
pub struct HubRecords {
    pub(super) records: ByRevision<Record>,
    /// A late reply, list or notice must not enter the copy carried onto a different connection.
    pub(crate) origin: std::sync::Weak<()>,
    pub(super) observations: ByRevision<Observation>,
    pub(super) subagents: ByChat<Subagent>,
    pub(super) proposals: ByChat<Proposal>,
    pub(super) open_questions: ByChat<OpenQuestion>,
    pub(super) replies_heard: ByChat<ReplyHeard>,
    pub(super) taken: Taken,
    /// Made when a view next looks after a change.
    pub(super) shown: OnceCell<Arc<Listed>>,
    pub(super) shown_observations: OnceCell<Arc<ObservationsListed>>,
    proposal_listings: ByRevision<ProposalListing>,
    shown_proposals: OnceCell<Arc<HashMap<ProposalId, Arc<ProposalListing>>>>,
    pub(super) artwork: Arc<super::snapshot::ServerArtwork>,
    related: HashMap<ChatId, FollowedChat>,
    starts: Arc<HashMap<ChatId, Vec<related_records::Start>>>,
    chat_references: Arc<HashMap<ChatId, Arc<Reference>>>,
    pub(super) directory: Option<Arc<Directory>>,
    pub(super) details: Arc<Details>,
    pub(in crate::records) terminals: Arc<Terminals>,
    pub(in crate::records) workspace_errors: Arc<WorkspaceErrors>,
    pub(super) agents: Arc<Agents>,
}

#[derive(Debug, Default)]
struct FollowedChat {
    readers: usize,
    last: Weak<related_records::Snapshot>,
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
    /// A record or a hub-level observation missing from the list is gone, unless the copy held is newer than the list.
    pub fn apply_list(&mut self, mut list: Records) -> bool {
        let at = list.rev;
        let observations = std::mem::take(&mut list.observations);
        let records = self.records.apply_list(&Level::Hub, at, list.into_records(), &mut self.taken);
        let observed = self.observations.apply_list(&Level::Hub, at, observations, &mut self.taken);
        if records {
            self.prune_artwork();
            self.shown.take();
        }
        if observed {
            self.shown_observations.take();
        }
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
            // Kept apart, since they're kept only for the chats a view shows, and a list of everything says nothing
            // of them.
            Record::Subagent(subagent) => {
                self.related.contains_key(&subagent.chat_id) && self.subagents.apply(subagent)
            }
            Record::Proposal(proposal) => {
                self.related.contains_key(&proposal.chat_id) && self.proposals.apply(proposal)
            }
            Record::OpenQuestion(q) => self.related.contains_key(&q.chat_id) && self.open_questions.apply(q),
            Record::ReplyHeard(heard) => self.related.contains_key(&heard.chat_id) && self.replies_heard.apply(heard),
            Record::Workspace(_) | Record::Terminal(_) | Record::Comment(_) => false,
            listed @ (Record::Project(_)
            | Record::Provider(_)
            | Record::Repository(_)
            | Record::HubSettings(_)
            | Record::Account(_)
            | Record::NewWorkspaceDraft(_)
            | Record::GithubAccount(_)
            | Record::GithubSignIn(_)
            | Record::GithubApp(_)
            | Record::ToolServer(_)
            | Record::ModelList(_)) => self.apply_listed(listed),
        }
    }

    fn apply_listed(&mut self, record: Record) -> bool {
        let server = matches!(record, Record::ToolServer(_));
        let changed = self.records.apply(record, &mut self.taken);
        if changed && server {
            self.prune_artwork();
        }
        if changed {
            self.shown.take();
        }
        changed
    }

    pub(super) fn remove(&mut self, key: &RecordKey, rev: Rev) -> bool {
        match key {
            RecordKey::Subagent { chat_id, .. }
            | RecordKey::OpenQuestion { chat_id, .. }
            | RecordKey::ReplyHeard { chat_id, .. }
                if !self.related.contains_key(chat_id) =>
            {
                false
            }
            RecordKey::Subagent { chat_id, subagent } => self.subagents.remove(chat_id, subagent.clone(), rev),
            RecordKey::OpenQuestion { chat_id, question_id } => {
                self.open_questions.remove(chat_id, question_id.clone(), rev)
            }
            RecordKey::ReplyHeard { chat_id, message } => self.replies_heard.remove(chat_id, message.clone(), rev),
            // It names no chat, so no level's subscription is sent it, as `HubNotice::level` says.
            RecordKey::Proposal { .. }
            | RecordKey::Workspace { .. }
            | RecordKey::Comment { .. }
            | RecordKey::Terminal { .. } => false,
            listed @ (RecordKey::Project { .. }
            | RecordKey::Repository { .. }
            | RecordKey::HubSettings
            | RecordKey::NewWorkspaceDraft
            | RecordKey::Account { .. }
            | RecordKey::GithubAccount { .. }
            | RecordKey::GithubSignIn { .. }
            | RecordKey::GithubApp { .. }
            | RecordKey::ToolServer { .. }
            | RecordKey::Provider { .. }
            | RecordKey::ModelList(_)
            | RecordKey::Unknown) => {
                let changed = self.records.remove(listed, rev, &mut self.taken);
                if changed && matches!(key, RecordKey::ToolServer { .. }) {
                    self.prune_artwork();
                }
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
            Arc::new(ObservationsListed::of(held))
        });
        Snapshot {
            records: records.clone(),
            observations: observations.clone(),
            artwork: self.artwork.clone(),
            subagents: self.subagents.listed(),
            proposals: self.proposals.listed(),
            open_questions: self.open_questions.listed(),
            replies_heard: self.replies_heard.listed(),
            agents: self.agents.clone(),
            starts: self.starts.clone(),
            chat_references: self.chat_references.clone(),
            directory: self.directory.clone(),
            details: self.details.clone(),
            terminals: self.terminals.clone(),
            workspace_errors: self.workspace_errors.clone(),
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

    /// One more follower of `chat`, whose records are kept while any follows it.
    pub(crate) fn want_chat(&mut self, chat: &ChatId) {
        self.related.entry(chat.clone()).or_default().readers += 1;
    }

    pub(crate) fn forget_chat(&mut self, chat: &ChatId) -> bool {
        let Some(followed) = self.related.get_mut(chat) else { return false };
        followed.readers -= 1;
        if followed.readers != 0 {
            return false;
        }
        self.keep_artwork(chat);
        self.related.remove(chat);
        let level = Level::Chat { id: chat.clone() };
        let mut changed = self.let_go_of(&level);
        changed |= self.subagents.forget(&level);
        changed |= self.proposals.forget(&level);
        changed |= self.replies_heard.forget(&level);
        changed |= self.open_questions.forget(&level);
        if self.starts.contains_key(chat) {
            Arc::make_mut(&mut self.starts).remove(chat);
            changed = true;
        }
        changed
    }

    /// Several windows can wake on the same publication. Fold it only once.
    pub(crate) fn related(&mut self, list: &Arc<related_records::Snapshot>) -> bool {
        let chat = &list.chat_id;
        let Some(followed) = self.related.get_mut(chat) else { return false };
        if std::ptr::eq(followed.last.as_ptr(), Arc::as_ptr(list)) {
            return false;
        }
        followed.last = Arc::downgrade(list);
        let mut changed = self.starts.get(chat).map_or(&[][..], Vec::as_slice) != list.starts;
        if changed {
            Arc::make_mut(&mut self.starts).insert(chat.clone(), list.starts.clone());
        }
        let level = Level::Chat { id: chat.clone() };
        let observations = list.observations.iter().cloned().map(Observation::from);
        if self.observations.apply_list(&level, list.rev, observations, &mut self.taken) {
            self.shown_observations.take();
            changed = true;
        }
        changed |= self.subagents.apply_list(chat, &list.subagents, list.rev);
        changed |= self.proposals.apply_list(chat, &list.proposals, list.rev);
        changed |= self.open_questions.apply_list(chat, &list.open_questions, list.rev);
        changed |= self.replies_heard.apply_list(chat, &list.replies_heard, list.rev);
        changed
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
        for followed in self.related.values_mut() {
            followed.last = Weak::new();
        }
        self.records.connected_again(&mut self.taken);
        self.observations.connected_again(&mut self.taken);
        self.subagents.connected_again();
        self.proposals.connected_again();
        self.proposal_listings.connected_again(&mut self.taken);
        self.open_questions.connected_again();
        self.replies_heard.connected_again();
    }

    pub fn apply_chip_references(&mut self, chats: HashMap<ChatId, Arc<Reference>>) -> bool {
        let changed = *self.chat_references != chats;
        if changed {
            self.chat_references = Arc::new(chats);
        }
        changed
    }

    pub(crate) fn set_agents(&mut self, agents: Agents) -> bool {
        let changed = agents != *self.agents;
        if changed {
            self.agents = Arc::new(agents);
        }
        changed
    }
}
