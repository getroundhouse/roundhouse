use parking_lot::Mutex;
use protocol::client::listed::Listed;
use protocol::client::subscriptions::Subject;
use protocol::model::Level;

use crate::client::follow::{Reach, Source};
use crate::client::subscribing::Changing;
use crate::client::{Connection, Result, Subscription, SubscriptionItem};
use crate::records::HubRecords;

/// A workspace, or an issue or a pull request a chip shows.
pub(in crate::client) trait AtLevel: Clone + PartialEq + 'static {
    type Wanted: Send + 'static;

    /// Whether the hub lists each before it answers the request that follows it, as it does a workspace. If so, one
    /// with no list once that's answered was refused, and what was held of it is let go of.
    const LISTED_BEFORE_ANSWER: bool;

    /// Each that `wanted` says is followed, once.
    fn wanted(wanted: &Self::Wanted) -> Vec<Self>;

    fn subject(self) -> Subject;

    fn level(self) -> Level;

    fn at(level: Level) -> Option<Self>;

    /// Returns whether that changed `records`, which a list of another kind doesn't.
    fn take_list(records: &mut HubRecords, listed: Listed) -> bool;
}

/// What's held through one is let go of once it isn't followed.
pub(in crate::client) struct LevelSource<L> {
    records: Reach<HubRecords>,
    changing: Option<Changing>,
    /// Isn't asked for again until it changes, so a start the hub refused isn't sent again each time what's wanted is
    /// said again unchanged.
    followed: Vec<L>,
}

impl<L: AtLevel> LevelSource<L> {
    pub(in crate::client) fn new(records: Reach<HubRecords>) -> Self {
        LevelSource { records, changing: None, followed: Vec::new() }
    }

    fn followed_now(&mut self, wanted: Vec<L>) {
        let before = std::mem::replace(&mut self.followed, wanted);
        for gone in before.into_iter().filter(|one| !self.followed.contains(one)) {
            self.records.change(|records| records.let_go_of(&gone.level()));
        }
    }

    fn subjects(wanted: &[L]) -> Vec<Subject> {
        wanted.iter().cloned().map(L::subject).collect()
    }
}

impl<L: AtLevel> Source for LevelSource<L> {
    type Held = L::Wanted;

    fn resume(&mut self, connection: &Connection, held: &Mutex<L::Wanted>) -> Result<Subscription> {
        self.changing = None;
        let wanted = L::wanted(&held.lock());
        let (subscription, _refused) = connection.follow_all(Self::subjects(&wanted))?;
        self.followed_now(wanted);
        if L::LISTED_BEFORE_ANSWER {
            let mut listed = Vec::new();
            for item in subscription.items.try_iter() {
                if let SubscriptionItem::Listed(_) = &item
                    && let Some(one) = item.level().and_then(L::at)
                {
                    listed.push(one);
                }
                self.apply(connection, held, item)?;
            }
            for one in self.followed.iter().filter(|one| !listed.contains(one)) {
                self.records.change(|records| records.let_go_of(&one.clone().level()));
            }
        }
        self.changing = Some(subscription.changing());
        Ok(subscription)
    }

    /// What's sent of one no longer followed, already on its way as it was let go of, is dropped, so it can't bring
    /// back what was let go of.
    fn apply(&mut self, _: &Connection, _: &Mutex<L::Wanted>, item: SubscriptionItem) -> Result<bool> {
        let Some(one) = item.level().and_then(L::at) else { return Ok(false) };
        if !self.followed.contains(&one) {
            return Ok(false);
        }
        match item {
            SubscriptionItem::Listed(listed) => {
                self.records.change(|records| L::take_list(records, *listed));
            }
            SubscriptionItem::Notice(notice) => {
                self.records.change(|records| records.apply_notice(*notice));
            }
            SubscriptionItem::Event(_)
            | SubscriptionItem::Tail(_)
            | SubscriptionItem::Delta(_)
            | SubscriptionItem::Terminal(_)
            | SubscriptionItem::TerminalPicture(_) => {}
        }
        // What's held here is what's wanted, which nothing the hub sends changes.
        Ok(false)
    }

    fn asked(&mut self, connection: Option<&Connection>, held: &Mutex<L::Wanted>, _: &dyn Fn()) -> Result<bool> {
        let wanted = L::wanted(&held.lock());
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
