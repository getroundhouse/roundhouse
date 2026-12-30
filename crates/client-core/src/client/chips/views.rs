use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use protocol::model::ChatId;

use super::held::{ChipKey, ChipsShown};
use super::references::References;
use crate::client::chips::source::ChipSource;
use crate::client::follow::{Following, Reach};
use crate::client::{Connection, Lists};
use crate::records::HubRecords;

/// Follows the chips every view made from this shows, until every clone of this, and every view, has gone.
#[derive(Clone)]
pub struct ChipFeed {
    follow: Following<ChipsShown>,
    references: Arc<References>,
    next_view: Arc<AtomicU64>,
}

impl ChipFeed {
    pub(in crate::client) fn start(
        connection: Option<&Connection>,
        records: Reach<HubRecords>,
        lists: Arc<Mutex<Lists>>,
    ) -> ChipFeed {
        let references = Arc::new(References::new(lists, records.clone()));
        let follow = Following::start(connection, ChipsShown::default(), move || ChipSource::new(records));
        ChipFeed { follow, references, next_view: Arc::new(AtomicU64::new(0)) }
    }

    pub(crate) fn reconnect(&self, connection: &Connection) {
        self.follow.reconnect(connection);
    }

    pub fn view(&self) -> ChipView {
        let id = self.next_view.fetch_add(1, Ordering::Relaxed);
        self.follow.quietly(|held| held.add(id));
        ChipView { feed: self.clone(), id }
    }

    /// Every chip the views show, which a test that draws them waits for the hub to say.
    #[cfg(any(test, feature = "testing"))]
    pub fn shown(&self) -> Vec<ChipKey> {
        self.follow.read(ChipsShown::shown)
    }

    /// The hub answers on a separate thread. A few identical frames can still show the placeholder for a chip.
    #[cfg(any(test, feature = "testing"))]
    pub fn unsaid(&self, records: &crate::records::Snapshot) -> Vec<String> {
        use protocol::model::Observed;

        self.shown()
            .into_iter()
            .filter_map(|chip| match chip {
                ChipKey::Github(ask) => matches!(records.reference_said(&ask), Observed::NotKnown)
                    .then(|| format!("{}#{}", ask.repository, ask.number)),
                ChipKey::Proposal(id) => records.proposal_listing(&id).is_none().then(|| id.to_string()),
            })
            .collect()
    }
}

pub struct ChipView {
    feed: ChipFeed,
    id: u64,
}

impl ChipView {
    pub fn show_chats(&self, chats: Vec<ChatId>) {
        self.feed.references.chats(self.id, chats);
    }

    pub fn show(&self, chips: Vec<ChipKey>) {
        self.feed.follow.quietly(|held| held.show(self.id, chips));
        self.feed.follow.wake();
    }
}

impl Drop for ChipView {
    fn drop(&mut self) {
        self.show_chats(Vec::new());

        self.feed.follow.quietly(|held| held.hide(self.id));
        self.feed.follow.wake();
    }
}
