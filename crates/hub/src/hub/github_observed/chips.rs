use std::collections::HashSet;

use protocol::model::{ReferenceAsk, ReferenceSaid};

use crate::github_cache::{Item, KeptSummary, Told};
use crate::hub::Hub;
use crate::hub::observations::{Keeper, Referenced};

#[derive(Default)]
pub(super) struct Chips {
    followed: HashSet<ReferenceAsk>,
    /// Those whose summary the cache kept a read of since they were followed. Only a read the cache keeps adds one, so
    /// working everything out again makes nothing current that wasn't.
    read: HashSet<ReferenceAsk>,
}

impl Hub {
    pub(super) async fn forget_unkept_chips(&self) {
        for ask in self.observations.kept_of::<Referenced>() {
            if self.github_cache.summary_kept(&item_of(&ask)).is_none() {
                self.observation_gone::<Referenced>(ask).await;
            }
        }
    }

    /// Leaves it as it is where the cache has nothing of it, as before its first read.
    async fn work_out_chip(&self, ask: &ReferenceAsk, current: bool) {
        let Some(KeptSummary { found, read_at_ms, failed_since }) = self.github_cache.summary_kept(&item_of(ask))
        else {
            return;
        };
        let Some(said) = ReferenceSaid::of(found.as_ref()) else { return };
        if current && !failed_since {
            self.observation_kept_by::<Referenced>(ask.clone(), Keeper::Hub).await;
        } else {
            self.observation_no_longer_kept_by::<Referenced>(ask.clone(), Keeper::Hub, self.now_ms()).await;
        }
        self.observation_worked_out::<Referenced>(ask.clone(), said, read_at_ms).await;
    }
}

impl Chips {
    pub(super) async fn follow_now(&mut self, hub: &Hub) {
        let now = hub.followers.reference_asks();
        for ask in now.difference(&self.followed) {
            hub.work_out_chip(ask, false).await;
        }
        for ask in self.followed.difference(&now) {
            self.read.remove(ask);
            hub.observation_no_longer_kept_by::<Referenced>(ask.clone(), Keeper::Hub, hub.now_ms()).await;
        }
        self.followed = now;
    }

    pub(super) async fn told(&mut self, hub: &Hub, told: &Told) {
        let Told { kept, forgotten, .. } = told;
        for ask in self.asks(hub) {
            let item = item_of(&ask);
            if forgotten.contains(&item) {
                self.read.remove(&ask);
                hub.observation_gone::<Referenced>(ask).await;
            } else if kept.contains(&item) || told.brief_changed.contains(&item) {
                if kept.contains(&item) && self.followed.contains(&ask) {
                    self.read.insert(ask.clone());
                }
                hub.work_out_chip(&ask, self.read.contains(&ask)).await;
            }
        }
    }

    pub(super) async fn work_out_all(&self, hub: &Hub) {
        for ask in self.asks(hub) {
            hub.work_out_chip(&ask, self.read.contains(&ask)).await;
        }
    }

    fn asks(&self, hub: &Hub) -> HashSet<ReferenceAsk> {
        let mut asks = self.followed.clone();
        asks.extend(hub.observations.kept_of::<Referenced>());
        asks
    }
}

pub(super) fn item_of(ask: &ReferenceAsk) -> Item {
    Item::new(&ask.repository, ask.number)
}
