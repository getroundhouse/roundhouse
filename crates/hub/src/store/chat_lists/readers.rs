//! Register before reading. Only committed changes can wake a reader. A subscription holds no scheduler.
//!
//! A writer reports the facts it changed. The tables here say which views read each one.
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use protocol::model::{ChatId, StartedBy, WorkspaceId};
use tokio::sync::watch;

use super::super::{Judged, Store};
use super::Index;

/// A live read. Each reads again by itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum View {
    Needs,
    Conversations,
    Controls(ChatId),
    Reference(ChatId),
    Meta(ChatId),
    Queue(ChatId),
    Background(ChatId),
    Composer(ChatId),
    Decision(ChatId),
    Related(ChatId),
    Chats(WorkspaceId),
    Detail(WorkspaceId),
    Terminals(WorkspaceId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fact {
    /// The chat was created, or something else its revision covers.
    Record,
    Title,
    /// Its latest reply, how far it's been read, and whether it's closed.
    Reading,
    /// Whether it's waiting for the person or stopped short.
    Attention,
    Draft,
    /// The draft went from empty to not, or back.
    Drafted,
    /// An open approval, or the answer being drafted to one.
    Decision,
    /// What the pickers choose. Also reported for a pick that changes nothing, since its reply names a revision.
    Settings,
    /// How current the worker's reports are, and what's on its way there.
    Connection,
    /// Anything else the scheduler decides from.
    Work,
    Queue,
    Tasks,
    Follows,
    Questions,
    /// What's typed in answer to an open question.
    Answers,
    Subagents,
    Proposals,
    /// How far a reply was read out.
    Heard,
    Conversation,
    /// When the agent's cache expires.
    Expiration,
    /// The row of its workspace, as when a person's action moves when it was last used.
    Workspace,
    Deleted,
}

/// The database has none of its terminals, nor what a worker or GitHub says of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WorkspaceFact {
    Row,
    /// Its title or status, which notifications read too.
    Label,
    Setup,
    Comments,
    Terminals,
    Lines,
    PullRequest,
    /// Anything else a worker or GitHub says of it.
    Observed,
    /// With every chat in it.
    Deleted,
}

type ReadOf = (fn(&ChatId, &WorkspaceId) -> View, &'static [Fact]);

/// What each view reads of a chat. Its deletion reaches them all. The workspace index reads what the chat list does.
const READS: [ReadOf; 11] = {
    use Fact::{
        Answers, Attention, Connection, Conversation, Decision, Draft, Drafted, Expiration, Follows, Heard, Proposals,
        Questions, Queue, Reading, Record, Settings, Subagents, Tasks, Title, Work,
    };
    [
        (|_, _| View::Needs, &[Title, Reading, Attention]),
        (|_, _| View::Conversations, &[Conversation]),
        (|id, _| View::Controls(id.clone()), &[Record, Settings, Connection, Work, Queue]),
        (|id, _| View::Reference(id.clone()), &[Record, Title, Work, Follows]),
        (|id, _| View::Meta(id.clone()), &[Title, Reading]),
        (|id, _| View::Queue(id.clone()), &[Queue]),
        (|id, _| View::Background(id.clone()), &[Tasks, Follows]),
        (|id, _| View::Composer(id.clone()), &[Draft]),
        (|id, _| View::Decision(id.clone()), &[Decision]),
        (|id, _| View::Related(id.clone()), &[Questions, Answers, Subagents, Proposals, Heard]),
        (|_, id| View::Chats(id.clone()), &[Record, Title, Reading, Drafted, Work, Follows, Questions, Expiration]),
    ]
};

#[derive(Default)]
pub(in crate::store) struct Reads {
    views: Mutex<HashMap<View, watch::Sender<()>>>,
    deleted: Mutex<HashSet<ChatId>>,
    index: Mutex<Weak<Index>>,
}

impl Store {
    pub(crate) fn watch(&self, view: View) -> watch::Receiver<()> {
        let mut views = self.chat_reads.views.lock();
        // Reclaim abandoned keys before growing the map. Opening many links needn't scan all the earlier ones.
        if views.len() == views.capacity() && !views.contains_key(&view) {
            views.retain(|_, sender| sender.receiver_count() != 0);
        }
        views.entry(view).or_default().subscribe()
    }

    fn wake(&self, view: &View) {
        if let Some(sender) = self.chat_reads.views.lock().get(view) {
            sender.send_replace(());
        }
    }

    /// Call after commit, once for everything it changed, so each view reads again at most once.
    pub(crate) fn chat_changed(&self, id: &ChatId, workspace: &WorkspaceId, facts: &[Fact]) {
        for (view, reads) in READS {
            if facts.iter().any(|fact| *fact == Fact::Deleted || reads.contains(fact)) {
                let view = view(id, workspace);
                self.wake(&view);
                if matches!(view, View::Chats(_)) {
                    self.in_index(|index| index.changed(workspace, true));
                }
            }
        }
        if facts.contains(&Fact::Workspace) {
            self.workspace_changed(workspace, &[WorkspaceFact::Row]);
        }
    }

    /// As [`Self::chat_changed`]. What isn't in the database is reported once it can be read.
    pub(crate) fn workspace_changed(&self, id: &WorkspaceId, facts: &[WorkspaceFact]) {
        use WorkspaceFact::{Comments, Deleted, Label, Lines, Observed, PullRequest, Row, Setup, Terminals};

        let any = |reads: &[WorkspaceFact]| facts.iter().any(|fact| reads.contains(fact));
        if any(&[Label]) {
            self.wake(&View::Needs);
        }
        if any(&[Deleted]) {
            self.wake(&View::Chats(id.clone()));
        }
        if any(&[Terminals, Deleted]) {
            self.wake(&View::Terminals(id.clone()));
        }
        if any(&[Row, Label, Setup, Comments, PullRequest, Observed, Deleted]) {
            self.wake(&View::Detail(id.clone()));
        }
        if any(&[Row, Label, Deleted]) {
            self.in_index(|index| index.changed(id, any(&[Deleted])));
        }
        if any(&[Lines, PullRequest]) {
            self.in_index(|index| index.observations_changed(id));
        }
    }

    /// What a commit did to follows, proposals, and chats besides the one it was for.
    pub(crate) fn judged(&self, judged: &Judged) {
        for (chat, workspace) in &judged.chats {
            self.chat_changed(chat, workspace, &[Fact::Record, Fact::Attention]);
        }
        for follow in &judged.changed {
            self.chat_changed(&follow.chat_id, &follow.workspace_id, &[Fact::Follows]);
        }
        for proposal in &judged.proposals {
            self.chat_changed(&proposal.chat_id, &proposal.workspace_id, &[Fact::Proposals]);
        }
    }

    /// A chat or workspace `by` started was made, changed or deleted.
    pub(in crate::store) fn starts_changed(&self, by: &StartedBy) {
        if let StartedBy::Chat { chat_id, call: Some(_) } = by {
            self.wake(&View::Related(chat_id.clone()));
        }
    }

    /// What's observed of the chat, which isn't in the database, can be read.
    pub(crate) fn chat_observed(&self, id: &ChatId) {
        self.wake(&View::Related(id.clone()));
    }

    pub(crate) fn watch_index(&self) -> Arc<Index> {
        let mut slot = self.chat_reads.index.lock();
        if let Some(index) = slot.upgrade() {
            return index;
        }
        let index = Arc::new(Index::default());
        *slot = Arc::downgrade(&index);
        index
    }

    fn in_index(&self, change: impl FnOnce(&Index)) {
        if let Some(index) = self.chat_reads.index.lock().upgrade() {
            change(&index);
        }
    }

    /// Stale readers and file cleanup can outlive deletion. Reserve the ID until this hub exits.
    pub(crate) fn chat_was_deleted(&self, id: &ChatId) -> bool {
        self.chat_reads.deleted.lock().contains(id)
    }

    /// Call after commit while still holding the writer, before another create can claim the ID.
    pub(in crate::store) fn chat_deleted(&self, id: &ChatId, workspace: &WorkspaceId) {
        self.chat_reads.deleted.lock().insert(id.clone());
        self.chat_changed(id, workspace, &[Fact::Deleted]);
    }
}
