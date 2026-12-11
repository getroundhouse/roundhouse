use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use protocol::model::ReferenceAsk;

use super::held::GithubHeld;
use crate::client::Connection;
use crate::client::at_level::LevelSource;
use crate::client::follow::{Following, Reach};
use crate::records::HubRecords;

/// Follows the chips every view made from this shows, until every clone of this, and every view, has gone.
#[derive(Clone)]
pub struct GithubFeed {
    follow: Following<GithubHeld>,
    next_view: Arc<AtomicU64>,
}

impl GithubFeed {
    pub(in crate::client) fn start(connection: Option<&Connection>, records: Reach<HubRecords>) -> GithubFeed {
        let follow =
            Following::start(connection, GithubHeld::default(), move || LevelSource::<ReferenceAsk>::new(records));
        GithubFeed { follow, next_view: Arc::new(AtomicU64::new(0)) }
    }

    pub(crate) fn reconnect(&self, connection: &Connection) {
        self.follow.reconnect(connection);
    }

    pub fn view(&self) -> GithubView {
        let id = self.next_view.fetch_add(1, Ordering::Relaxed);
        self.follow.quietly(|held| held.add(id));
        GithubView { feed: self.clone(), id }
    }

    /// Every chip the views show, which a test that draws them waits for the hub to say.
    #[cfg(any(test, feature = "testing"))]
    pub fn shown(&self) -> Vec<ReferenceAsk> {
        self.follow.read(GithubHeld::shown)
    }
}

pub struct GithubView {
    feed: GithubFeed,
    id: u64,
}

impl GithubView {
    pub fn show(&self, chips: Vec<ReferenceAsk>) {
        self.feed.follow.quietly(|held| held.show(self.id, chips));
        self.feed.follow.wake();
    }
}

impl Drop for GithubView {
    fn drop(&mut self) {
        self.feed.follow.quietly(|held| held.hide(self.id));
        self.feed.follow.wake();
    }
}
