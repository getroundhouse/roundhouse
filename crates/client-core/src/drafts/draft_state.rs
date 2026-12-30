use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use protocol::client::chat_drafts::{self, KeptDecision};
use protocol::model::{
    ApprovalId, AttachmentId, ChatId, CommentDraft, DecisionDraft, Draft, DraftToKeep, NewWorkspaceDraft,
    NewWorkspaceDraftToKeep, Rev, WorkspaceId,
};

use super::keeper;
use crate::{Connection, FileToSend};

/// The longest a change waits to be kept while typing goes on, so typing a word isn't a call for each letter.
pub(crate) const PAUSE: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DraftKey {
    Composer(ChatId),
    Decision(ChatId, ApprovalId),
    Question(ChatId, protocol::model::ApprovalId),
    Comment(WorkspaceId),
    NewWorkspace,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FilesFor {
    Chat(ChatId),
    NewWorkspace,
}

impl FilesFor {
    pub(crate) fn key(&self) -> DraftKey {
        match self {
            Self::Chat(id) => DraftKey::Composer(id.clone()),
            Self::NewWorkspace => DraftKey::NewWorkspace,
        }
    }
}

/// `None` for a decision or a comment with nothing in it.
#[derive(Clone, Debug, PartialEq)]
pub enum DraftChange {
    Composer(ChatId, DraftToKeep),
    Decision(ChatId, ApprovalId, Option<DecisionDraft>),
    Question(protocol::client::drafts::ChatQuestionAnswers),
    Comment(WorkspaceId, Option<CommentDraft>),
    NewWorkspace(NewWorkspaceDraftToKeep),
}

impl DraftChange {
    pub(crate) fn key(&self) -> DraftKey {
        match self {
            Self::Composer(id, _) => DraftKey::Composer(id.clone()),
            Self::Question(q) => DraftKey::Question(q.id.clone(), q.question_id.clone()),
            Self::Decision(id, approval, _) => DraftKey::Decision(id.clone(), approval.clone()),
            Self::Comment(id, _) => DraftKey::Comment(id.clone()),
            Self::NewWorkspace(_) => DraftKey::NewWorkspace,
        }
    }
}

#[derive(Clone)]
pub struct KeptDraft {
    pub(super) key: DraftKey,
    pub(super) copy: Agreed,
}

impl KeptDraft {
    pub fn composer(chat: &chat_drafts::KeptDraft) -> Self {
        let copy = Agreed { rev: chat.rev, said: Said::Composer(chat.draft.clone()) };
        Self { key: DraftKey::Composer(chat.id.clone()), copy }
    }

    pub fn question(q: &protocol::model::OpenQuestion) -> Self {
        let key = DraftKey::Question(q.chat_id.clone(), q.question_id.clone());
        Self { key, copy: Agreed { rev: q.rev, said: Said::Question(q.draft.clone()) } }
    }

    pub fn decision(chat: &KeptDecision) -> Self {
        let copy = Agreed { rev: chat.rev, said: Said::Decision(chat.draft.clone()) };
        Self { key: DraftKey::Decision(chat.id.clone(), chat.approval.clone()), copy }
    }

    pub fn comment(workspace: &protocol::client::workspaces::WorkspaceDetail) -> Self {
        let copy = Agreed { rev: workspace.rev, said: Said::Comment(workspace.comment_draft.clone()) };
        Self { key: DraftKey::Comment(workspace.id.clone()), copy }
    }

    pub fn new_workspace(draft: &NewWorkspaceDraft) -> Self {
        Self { key: DraftKey::NewWorkspace, copy: Agreed { rev: draft.rev, said: Said::new_workspace(draft) } }
    }
}

/// A clone is another handle on the same thread, which ends once every handle has gone.
#[derive(Clone)]
pub struct Drafts {
    pub(super) requests: flume::Sender<Request>,
    pub(super) counts: Counts,
    pub(super) caught_up: flume::Receiver<()>,
}

/// Its fields share one lock, so a draft never counts as having nothing on its way before its last change's kept copy
/// is known.
#[derive(Default)]
pub(super) struct Counted {
    pub(super) generation: u64,
    pub(super) unkept: HashMap<DraftKey, usize>,
    /// What a recreated composer or question card shows until its record catches up.
    pub(super) on_its_way: HashMap<DraftKey, DraftChange>,
    /// The hub's copy as it kept a change from here, or one this client took from a record, whichever is newer.
    pub(super) agreed: HashMap<DraftKey, Agreed>,
    /// Show the record once it includes the change we saw on replay. A refused edit can take any revision.
    pub(super) overruled: HashMap<DraftKey, Rev>,
}

impl Counted {
    fn reconnect(&mut self) {
        self.generation += 1;
        // Keep the displayed value for comparison, even when the next snapshot is empty.
        for (key, copy) in &mut self.agreed {
            if matches!(key, DraftKey::Composer(_) | DraftKey::Decision(..) | DraftKey::Comment(_)) {
                copy.rev = Rev::default();
            }
        }
        for (key, rev) in &mut self.overruled {
            if matches!(key, DraftKey::Composer(_) | DraftKey::Decision(..) | DraftKey::Comment(_)) {
                *rev = Rev::default();
            }
        }

        self.agreed.remove(&DraftKey::NewWorkspace);
        self.overruled.remove(&DraftKey::NewWorkspace);
    }
}

#[derive(Clone)]
pub(super) struct Agreed {
    pub(super) rev: Rev,
    pub(super) said: Said,
}

#[derive(Clone, PartialEq)]
pub(super) enum Said {
    Composer(Draft),
    Decision(Option<DecisionDraft>),
    Question(Vec<protocol::capability::asking::QuestionAnswer>),
    Comment(Option<CommentDraft>),
    /// With no revision, since a revision belongs to the record rather than to what it says.
    NewWorkspace(NewWorkspaceDraft),
}

impl Said {
    pub(super) fn new_workspace(draft: &NewWorkspaceDraft) -> Self {
        Self::NewWorkspace(NewWorkspaceDraft { rev: Rev::default(), ..draft.clone() })
    }

    pub(super) fn nothing(key: &DraftKey) -> Self {
        match key {
            DraftKey::Composer(_) => Self::Composer(Draft::default()),
            DraftKey::Question(..) => Self::Question(Vec::new()),
            DraftKey::Decision(..) => Self::Decision(None),
            DraftKey::Comment(_) => Self::Comment(None),
            DraftKey::NewWorkspace => Self::NewWorkspace(NewWorkspaceDraft::default()),
        }
    }
}

pub(super) type Counts = Arc<Mutex<Counted>>;

pub(super) enum Request {
    /// With when it was typed, by this device's clock.
    Changed {
        change: DraftChange,
        now: bool,
        typed_at_ms: i64,
    },
    Attach {
        to: FilesFor,
        file: FileToSend,
    },
    Detach {
        from: FilesFor,
        file: AttachmentId,
    },
    Reconnect(Connection, u64),
    Flush(flume::Sender<()>),
}

impl Drafts {
    /// Starts keeping drafts for a client with no view, such as a test's playing another client. A view keeps its
    /// drafts with its [`Hub`](crate::Hub)'s.
    pub fn start(connection: &Connection) -> Self {
        Self::started(Some(connection))
    }

    /// Without a connection, holds them until [`Drafts::reconnect`].
    pub(crate) fn started(connection: Option<&Connection>) -> Self {
        let (requests, received) = flume::unbounded();
        let (catching_up, caught_up) = flume::bounded(1);
        let counts = Counts::default();
        keeper::start(connection.cloned(), received, counts.clone(), catching_up);
        Self { requests, counts, caught_up }
    }

    /// A restored hub may start at a lower revision. Local changes still wait for their receipt.
    pub(crate) fn reconnect(&self, connection: &Connection) {
        let mut counts = self.counts.lock();
        counts.reconnect();
        let _ = self.requests.send(Request::Reconnect(connection.clone(), counts.generation));
    }

    /// Replaces the pending draft without postponing its next save, even while typing continues.
    pub fn typed(&self, change: DraftChange) {
        self.change(change, false);
    }

    /// Kept at once, for a change nobody's still typing, such as the composer emptied by sending.
    pub fn set(&self, change: DraftChange) {
        self.change(change, true);
    }

    /// Reaches the hub before any draft given after this is kept.
    pub fn attach(&self, to: FilesFor, file: FileToSend) {
        self.handed(&to.key());
        let _ = self.requests.send(Request::Attach { to, file });
    }

    /// Lets go of the file once the draft given before this is kept.
    pub fn detach(&self, from: FilesFor, file: &AttachmentId) {
        let _ = self.requests.send(Request::Detach { from, file: file.clone() });
    }

    /// Keeps everything given so far at once. The receiver hears once it's kept, or as far as it can get, such as
    /// without a connection.
    pub fn flushed(&self) -> flume::Receiver<()> {
        let (done, flushed) = flume::bounded(1);
        if let Err(flume::SendError(Request::Flush(done))) = self.requests.send(Request::Flush(done)) {
            let _ = done.send(());
        }
        flushed
    }

    pub fn unkept(&self, key: &DraftKey) -> bool {
        self.counts.lock().unkept.contains_key(key)
    }

    /// Each question has its own key. Its text can go when the group leaves the chat subscription.
    pub fn forget_question(&self, question: &protocol::model::OpenQuestion) {
        let key = DraftKey::Question(question.chat_id.clone(), question.question_id.clone());
        let mut counts = self.counts.lock();
        counts.agreed.remove(&key);
        counts.overruled.remove(&key);
    }

    /// Whether a record's draft was made elsewhere, such as in another client, so a client shows it rather than the one
    /// it has. Never while a draft of this client's is on its way, and [`Drafts::caught_up`] says once that's
    /// reached the hub.
    pub fn from_elsewhere(&self, kept: &KeptDraft) -> bool {
        let counts = self.counts.lock();
        if counts.unkept.contains_key(&kept.key) {
            return false;
        }
        if let Some(rev) = counts.overruled.get(&kept.key) {
            return kept.copy.rev >= *rev;
        }
        match counts.agreed.get(&kept.key) {
            Some(agreed) => kept.copy.rev > agreed.rev && kept.copy.said != agreed.said,
            None => kept.copy.said != Said::nothing(&kept.key),
        }
    }

    /// Says this client shows the draft a record says, so a newer record saying the same isn't from elsewhere.
    pub fn took(&self, kept: KeptDraft) {
        let mut counts = self.counts.lock();
        counts.overruled.remove(&kept.key);
        agree(&mut counts, kept.key, kept.copy);
    }

    /// Show an edit on its way first, then the newest draft from the hub. A save can return before the feed
    /// reaches that revision, so reopening from the record alone could lose a just-pasted image.
    pub fn take_composer(&self, chat: &chat_drafts::KeptDraft) -> DraftToKeep {
        let kept = KeptDraft::composer(chat);
        let mut counts = self.counts.lock();
        if let Some(DraftChange::Composer(_, draft)) = counts.on_its_way.get(&kept.key) {
            return draft.clone();
        }
        let draft = if let Some(agreed) = counts.agreed.get(&kept.key)
            && agreed.rev > chat.rev
            && let Said::Composer(draft) = &agreed.said
        {
            draft
        } else {
            counts.overruled.remove(&kept.key);
            agree(&mut counts, kept.key, kept.copy);
            &chat.draft
        };
        DraftToKeep {
            text: draft.text.clone(),
            files: draft.files.iter().map(|file| file.id.clone()).collect(),
            goal_budget_tokens: draft.goal_budget_tokens,
        }
    }

    pub fn take_decision(&self, draft: &KeptDecision) -> Option<DecisionDraft> {
        let kept = KeptDraft::decision(draft);
        let mut counts = self.counts.lock();
        if let Some(DraftChange::Decision(_, _, pending)) = counts.on_its_way.get(&kept.key) {
            return pending.clone();
        }
        if let Some(agreed) = counts.agreed.get(&kept.key)
            && agreed.rev > draft.rev
            && let Said::Decision(answer) = &agreed.said
        {
            return answer.clone();
        }
        counts.overruled.remove(&kept.key);
        agree(&mut counts, kept.key, kept.copy);
        draft.draft.clone()
    }

    pub fn take_question(
        &self,
        question: &protocol::model::OpenQuestion,
    ) -> Vec<protocol::capability::asking::QuestionAnswer> {
        let kept = KeptDraft::question(question);
        let mut counts = self.counts.lock();
        if let Some(DraftChange::Question(change)) = counts.on_its_way.get(&kept.key) {
            return change.answers.clone();
        }
        // A save can have returned before the subscription reaches that revision.
        if let Some(agreed) = counts.agreed.get(&kept.key)
            && agreed.rev > question.rev
            && let Said::Question(answers) = &agreed.said
        {
            return answers.clone();
        }
        counts.overruled.remove(&kept.key);
        agree(&mut counts, kept.key, kept.copy);
        question.draft.clone()
    }

    /// Says a draft now has nothing on its way, so a change [`Drafts::from_elsewhere`] held back can be shown. Signals
    /// not yet read gather into one, and each goes to one receiver, so one reader listens.
    pub fn caught_up(&self) -> &flume::Receiver<()> {
        &self.caught_up
    }

    pub(super) fn change(&self, change: DraftChange, now: bool) {
        let key = change.key();
        {
            let mut counts = self.counts.lock();
            count_handed(&mut counts, &key);
            if matches!(change, DraftChange::Composer(..) | DraftChange::Decision(..) | DraftChange::Question(_)) {
                counts.on_its_way.insert(key, change.clone());
            }
        }
        let _ = self.requests.send(Request::Changed { change, now, typed_at_ms: typed_now() });
    }

    pub(super) fn handed(&self, key: &DraftKey) {
        count_handed(&mut self.counts.lock(), key);
    }
}

/// Milliseconds since the Unix epoch. Stamped as handed over rather than as sent, so a change that waits for a
/// connection keeps when it was typed.
fn typed_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
}

/// Counts `key`'s draft as not yet kept before it's sent, so the thread can't count it down first.
fn count_handed(counts: &mut Counted, key: &DraftKey) {
    *counts.unkept.entry(key.clone()).or_default() += 1;
}

pub(super) fn agree(counts: &mut Counted, key: DraftKey, copy: Agreed) {
    if counts.agreed.get(&key).is_none_or(|agreed| copy.rev > agreed.rev) {
        counts.agreed.insert(key, copy);
    }
}
