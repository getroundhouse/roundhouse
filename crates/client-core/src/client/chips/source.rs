use parking_lot::Mutex;
use protocol::client::subscriptions::Subject;

use super::held::{ChipKey, ChipsShown};
use crate::client::follow::{Reach, Source};
use crate::client::subscribing::Changing;
use crate::client::{Connection, Result, Subscription, SubscriptionItem};
use crate::records::HubRecords;

/// What's held through one is let go of once it isn't followed.
pub(in crate::client) struct ChipSource {
    records: Reach<HubRecords>,
    changing: Option<Changing>,
    /// Isn't asked for again until it changes, so a start the hub refused isn't sent again each time what's wanted is
    /// said again unchanged.
    followed: Vec<ChipKey>,
}

impl ChipSource {
    pub(in crate::client) fn new(records: Reach<HubRecords>) -> Self {
        ChipSource { records, changing: None, followed: Vec::new() }
    }

    fn followed_now(&mut self, wanted: Vec<ChipKey>) {
        let before = std::mem::replace(&mut self.followed, wanted);
        for gone in before.into_iter().filter(|one| !self.followed.contains(one)) {
            self.records.change(|records| records.let_go_of(&gone.level()));
        }
    }

    fn subjects(wanted: &[ChipKey]) -> Vec<Subject> {
        wanted.iter().cloned().map(ChipKey::subject).collect()
    }
}

impl Source for ChipSource {
    type Held = ChipsShown;

    fn resume(&mut self, connection: &Connection, held: &Mutex<ChipsShown>) -> Result<Subscription> {
        self.changing = None;
        let wanted = held.lock().shown();
        let (subscription, _refused) = connection.follow_all(Self::subjects(&wanted))?;
        self.followed_now(wanted);
        self.changing = Some(subscription.changing());
        Ok(subscription)
    }

    /// What's sent of one no longer followed, already on its way as it was let go of, is dropped, so it can't bring
    /// back what was let go of.
    fn apply(&mut self, _: &Connection, _: &Mutex<ChipsShown>, item: SubscriptionItem) -> Result<bool> {
        let Some(one) = item.level().and_then(ChipKey::at) else { return Ok(false) };
        if !self.followed.contains(&one) {
            return Ok(false);
        }
        match item {
            SubscriptionItem::Listed(listed) => {
                self.records.change(|records| ChipKey::take_list(records, *listed));
            }
            SubscriptionItem::Notice(notice) => {
                self.records.change(|records| records.apply_notice(*notice));
            }
            SubscriptionItem::Terminal(_) | SubscriptionItem::TerminalPicture(_) => {}
        }
        // What's held here is what's wanted, which nothing the hub sends changes.
        Ok(false)
    }

    fn asked(&mut self, connection: Option<&Connection>, held: &Mutex<ChipsShown>, _: &dyn Fn()) -> Result<bool> {
        let wanted = held.lock().shown();
        let (Some(connection), Some(changing)) = (connection, &self.changing) else { return Ok(false) };
        if wanted == self.followed {
            return Ok(false);
        }
        changing.follow_only(connection, Self::subjects(&wanted))?;
        self.followed_now(wanted);
        Ok(false)
    }

    fn reconnected(&mut self) {
        self.changing = None;
    }
}
