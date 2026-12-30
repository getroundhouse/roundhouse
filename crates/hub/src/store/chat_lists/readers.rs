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
    /// What the chat's agent started.
    Starts(ChatId),
    Chats(WorkspaceId),
    Setup(WorkspaceId),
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
    Conversation,
    /// When the agent's cache expires.
    Expiration,
    /// The row of its workspace, as when a person's action moves when it was last used. The announcer reads and
    /// publishes that.
    Workspace,
    Deleted,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum WorkspaceFact {
    Row,
    /// Its title or status, which notifications read too.
    Label,
    Setup,
    /// What a worker or GitHub says of it, which isn't in the database.
    Observed,
    /// With every chat in it.
    Deleted,
}

type ReadOf = (fn(&ChatId, &WorkspaceId) -> View, &'static [Fact]);

/// What each view reads of a chat. Its deletion reaches them all. The workspace index reads what the chat list does.
const READS: [ReadOf; 11] = {
    use Fact::{
        Attention, Connection, Conversation, Decision, Draft, Drafted, Expiration, Follows, Questions, Queue, Reading,
        Record, Settings, Tasks, Title, Work,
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
        (|id, _| View::Starts(id.clone()), &[]),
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
    }

    pub(crate) fn workspace_changed(&self, id: &WorkspaceId, fact: WorkspaceFact) {
        match fact {
            WorkspaceFact::Row => self.in_index(|index| index.changed(id, false)),
            WorkspaceFact::Label => {
                self.wake(&View::Needs);
                self.in_index(|index| index.changed(id, false));
            }
            WorkspaceFact::Setup => self.wake(&View::Setup(id.clone())),
            WorkspaceFact::Observed => self.in_index(|index| index.observations_changed(id)),
            WorkspaceFact::Deleted => {
                self.wake(&View::Chats(id.clone()));
                self.in_index(|index| index.changed(id, true));
            }
        }
    }

    /// What a commit did to follows, and to chats besides the one it was for.
    pub(crate) fn judged(&self, judged: &Judged) {
        for (chat, workspace) in &judged.chats {
            self.chat_changed(chat, workspace, &[Fact::Record, Fact::Attention]);
        }
        for follow in &judged.changed {
            self.chat_changed(&follow.chat_id, &follow.workspace_id, &[Fact::Follows]);
        }
    }

    /// A chat or workspace `by` started was made, changed or deleted.
    pub(in crate::store) fn starts_changed(&self, by: &StartedBy) {
        if let StartedBy::Chat { chat_id, call: Some(_) } = by {
            self.wake(&View::Starts(chat_id.clone()));
        }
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
