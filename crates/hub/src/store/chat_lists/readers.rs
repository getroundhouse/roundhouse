//! Register before reading. Only committed changes can wake a reader. A subscription holds no scheduler.
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use protocol::model::{ChatId, WorkspaceId};
use tokio::sync::watch;

use super::super::Store;
use super::Index;

type Subscribers<K> = Mutex<HashMap<K, watch::Sender<()>>>;

#[derive(Default)]
pub(in crate::store) struct Reads {
    pub(super) needs: watch::Sender<()>,
    pub(super) conversations: watch::Sender<()>,
    queues: Subscribers<ChatId>,
    background: Subscribers<ChatId>,
    meta: Subscribers<ChatId>,
    composers: Subscribers<ChatId>,
    decisions: Subscribers<ChatId>,
    starts: Subscribers<ChatId>,
    setup: Subscribers<WorkspaceId>,
    chats: Subscribers<ChatId>,
    deleted: Mutex<HashSet<ChatId>>,
    lists: Subscribers<WorkspaceId>,
    index: Mutex<Weak<Index>>,
}

fn subscribe<K: Eq + Hash + Clone>(readers: &Subscribers<K>, key: &K) -> watch::Receiver<()> {
    let mut readers = readers.lock();
    // Reclaim abandoned keys before growing the map. Opening many links needn't scan all the earlier ones.
    if readers.len() == readers.capacity() && !readers.contains_key(key) {
        readers.retain(|_, sender| sender.receiver_count() != 0);
    }
    readers.entry(key.clone()).or_default().subscribe()
}

fn wake<K: Eq + Hash>(readers: &Subscribers<K>, key: &K) {
    if let Some(sender) = readers.lock().get(key) {
        sender.send_replace(());
    }
}

impl Store {
    pub(crate) fn watch_setup(&self, id: &WorkspaceId) -> watch::Receiver<()> {
        subscribe(&self.chat_reads.setup, id)
    }

    pub(in crate::store) fn setup_changed(&self, id: &WorkspaceId) {
        wake(&self.chat_reads.setup, id);
    }

    pub(crate) fn watch_starts(&self, caller: &ChatId) -> watch::Receiver<()> {
        subscribe(&self.chat_reads.starts, caller)
    }

    pub(in crate::store) fn starts_changed(&self, by: &protocol::model::StartedBy) {
        if let protocol::model::StartedBy::Chat { chat_id, call: Some(_) } = by {
            wake(&self.chat_reads.starts, chat_id);
        }
    }

    pub(crate) fn watch_composer(&self, id: &ChatId) -> watch::Receiver<()> {
        subscribe(&self.chat_reads.composers, id)
    }

    pub(crate) fn watch_decision(&self, id: &ChatId) -> watch::Receiver<()> {
        subscribe(&self.chat_reads.decisions, id)
    }

    pub(in crate::store) fn composer_changed(&self, id: &ChatId) {
        wake(&self.chat_reads.composers, id);
    }

    pub(in crate::store) fn decision_changed(&self, id: &ChatId) {
        wake(&self.chat_reads.decisions, id);
    }

    pub(crate) fn watch_queue(&self, id: &ChatId) -> watch::Receiver<()> {
        subscribe(&self.chat_reads.queues, id)
    }

    pub(crate) fn queue_changed(&self, id: &ChatId) {
        wake(&self.chat_reads.queues, id);
    }

    pub(crate) fn watch_background(&self, id: &ChatId) -> watch::Receiver<()> {
        subscribe(&self.chat_reads.background, id)
    }

    pub(crate) fn background_changed(&self, id: &ChatId) {
        wake(&self.chat_reads.background, id);
    }

    pub(crate) fn watch_meta(&self, id: &ChatId) -> watch::Receiver<()> {
        subscribe(&self.chat_reads.meta, id)
    }

    pub(crate) fn meta_changed(&self, id: &ChatId) {
        wake(&self.chat_reads.meta, id);
    }

    pub(crate) fn watch_chat(&self, id: &ChatId) -> watch::Receiver<()> {
        subscribe(&self.chat_reads.chats, id)
    }

    pub(crate) fn watch_chats(&self, id: &WorkspaceId) -> watch::Receiver<()> {
        subscribe(&self.chat_reads.lists, id)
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

    /// Stale readers and file cleanup can outlive deletion. Reserve the ID until this hub exits.
    pub(crate) fn chat_was_deleted(&self, id: &ChatId) -> bool {
        self.chat_reads.deleted.lock().contains(id)
    }

    /// Call after commit while still holding the writer, before another create can claim the ID.
    pub(in crate::store) fn chat_deleted(&self, id: &ChatId) {
        self.chat_reads.deleted.lock().insert(id.clone());
        self.chat_changed(id);
        self.queue_changed(id);
        self.background_changed(id);
        self.meta_changed(id);
        self.composer_changed(id);
        self.decision_changed(id);
        wake(&self.chat_reads.starts, id);
    }

    pub(crate) fn chat_changed(&self, id: &ChatId) {
        wake(&self.chat_reads.chats, id);
    }

    pub(crate) fn chat_list_changed(&self, id: &ChatId, workspace: &WorkspaceId) {
        self.chat_changed(id);
        self.meta_changed(id);
        self.chats_changed(workspace);
    }

    pub(crate) fn workspace_observations_changed(&self, workspace: &WorkspaceId) {
        if let Some(index) = self.chat_reads.index.lock().upgrade() {
            index.observations_changed(workspace);
        }
    }

    pub(crate) fn chats_changed(&self, workspace: &WorkspaceId) {
        wake(&self.chat_reads.lists, workspace);
        if let Some(index) = self.chat_reads.index.lock().upgrade() {
            index.changed(workspace, true);
        }
    }

    pub(crate) fn workspace_row_changed(&self, workspace: &WorkspaceId) {
        if let Some(index) = self.chat_reads.index.lock().upgrade() {
            index.changed(workspace, false);
        }
    }
}
