use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use protocol::client::chat_references::Reference;
use protocol::client::chats::ChatsClient;
use protocol::model::ChatId;

use crate::client::follow::{Following, Reach};
use crate::client::{ListWatch, Lists};
use crate::records::HubRecords;

pub(super) struct References {
    lists: Arc<Mutex<Lists>>,
    records: Reach<HubRecords>,
    following: OnceLock<Following<Shown>>,
}

#[derive(Default)]
struct Shown {
    chats: HashMap<u64, Vec<ChatId>>,
}

impl References {
    pub(super) fn new(lists: Arc<Mutex<Lists>>, records: Reach<HubRecords>) -> Self {
        Self { lists, records, following: OnceLock::new() }
    }

    pub(super) fn chats(&self, view: u64, ids: Vec<ChatId>) {
        self.update(!ids.is_empty(), |shown| {
            if ids.is_empty() {
                shown.chats.remove(&view).is_some()
            } else if shown.chats.get(&view) == Some(&ids) {
                false
            } else {
                shown.chats.insert(view, ids);
                true
            }
        });
    }

    fn update(&self, start: bool, change: impl FnOnce(&mut Shown) -> bool) {
        let following = if start {
            self.following.get_or_init(|| {
                let records = self.records.clone();
                let lists = self.lists.clone();
                Following::unstarted(Shown::default()).start_thread(None, move |_, shared, woken| {
                    let mut reads = Reads::default();
                    loop {
                        reads.follow(&shared.held.lock(), &lists);
                        if !reads.publish(&records) || !reads.wait(&woken) {
                            break;
                        }
                    }
                })
            })
        } else if let Some(following) = self.following.get() {
            following
        } else {
            return;
        };
        if following.quietly(change) {
            following.wake();
        }
    }
}

/// One observer per distinct visible link. The `ListWatch` drivers belong to the hub's shared session.
#[derive(Default)]
struct Reads {
    chats: HashMap<ChatId, ListWatch<Reference>>,
}

impl Reads {
    fn follow(&mut self, shown: &Shown, lists: &Mutex<Lists>) {
        let wanted: HashSet<_> = shown.chats.values().flatten().collect();
        self.chats.retain(|id, _| wanted.contains(id));
        let lists = lists.lock();
        let client: ChatsClient = lists.subscriptions.client();
        for id in wanted {
            self.chats.entry(id.clone()).or_insert_with(|| ListWatch::new(client.reference(id.clone())));
        }
    }

    fn publish(&self, records: &Reach<HubRecords>) -> bool {
        let chats = self
            .chats
            .iter()
            .filter_map(|(id, watch)| {
                let value = watch.current().ok()??.value;
                (value.id() == id).then(|| (id.clone(), value))
            })
            .collect();
        records.change(|held| held.apply_chip_references(chats))
    }

    fn wait(&self, woken: &flume::Receiver<()>) -> bool {
        let mut wait = flume::Selector::new().recv(woken, |result| result.is_ok());
        for chat in self.chats.values() {
            wait = wait.recv(chat.changed(), |_| true);
        }
        wait.wait()
    }
}
