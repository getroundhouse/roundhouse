//! Goes at client protocol 7. Clients on 6 route JSON subscriptions by ID through `frames::feed`.
//! One [`Subscription`] can change several subjects in one request and receive their items on one channel.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use parking_lot::Mutex;
use protocol::client::listed::Listed;
use protocol::client::subscriptions::{LogFrom, Refused, Subject, Subscribe, Subscribed, Subscription as Start};
use protocol::client::{ClientRequest, Request as _};
use protocol::model::{Level, Records, Seq, SessionId};

use super::connection::{Inner, subscription_channel};
use super::{ClientError, Connection, Ended, Result, SubscriptionItem};

/// Each channel's sender is kept while its [`Subscription`] lasts, even while it follows nothing, so its channel closes
/// only once the subscription ends, falls behind or loses its connection.
#[derive(Default)]
pub(super) struct Channels {
    of: HashMap<u64, u64>,
    senders: HashMap<u64, flume::Sender<SubscriptionItem>>,
}

impl Channels {
    pub(super) fn sender(&self, id: u64) -> Option<(u64, &flume::Sender<SubscriptionItem>)> {
        let channel = *self.of.get(&id)?;
        self.senders.get(&channel).map(|sender| (channel, sender))
    }

    /// Returns the subscription IDs whose items went to it.
    pub(super) fn end(&mut self, channel: u64) -> Vec<u64> {
        self.senders.remove(&channel);
        let ids = self.of.iter().filter(|(_, of)| **of == channel).map(|(id, _)| *id).collect::<Vec<_>>();
        self.of.retain(|_, of| *of != channel);
        ids
    }

    pub(super) fn clear(&mut self) {
        self.of.clear();
        self.senders.clear();
    }
}

/// Dropping it tells the hub to stop sending any of it.
pub struct Subscription {
    changing: Changing,
    pub items: flume::Receiver<SubscriptionItem>,
}

impl Subscription {
    pub fn ended(&self) -> Option<Ended> {
        let connection = &self.changing.connection;
        if connection.lagged.lock().contains(&self.changing.channel) {
            Some(Ended::FellBehind)
        } else if *connection.disconnected.lock() {
            Some(Ended::Disconnected)
        } else {
            None
        }
    }

    pub(super) fn changing(&self) -> Changing {
        self.changing.clone()
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let connection = &self.changing.connection;
        // In this order, so a delivery under way can't mark it as fallen behind after it's gone.
        let ids = connection.subscriptions.lock().end(self.changing.channel);
        connection.lagged.lock().remove(&self.changing.channel);
        self.changing.followed.lock().clear();
        if !ids.is_empty() {
            // Not waiting for the reply: this can run on any thread, and the reply doesn't matter.
            let _ = connection.send_only(Subscribe { stop: ids, start: Vec::new() }.into_request());
        }
    }
}

/// Once the subscription has ended, it changes nothing.
#[derive(Clone)]
pub(super) struct Changing {
    channel: u64,
    followed: Arc<Mutex<Vec<(u64, Level)>>>,
    connection: Arc<Inner>,
}

impl Changing {
    /// Stops what it no longer wants and starts what's new in one request. Returns the starts the hub refused, which it
    /// follows nothing of until it's asked again.
    pub(super) fn follow_only(&self, connection: &Connection, wanted: Vec<Subject>) -> Result<Vec<Refused>> {
        let (stop, start) = {
            let followed = self.followed.lock();
            let stop = (followed.iter())
                .filter(|(_, level)| !wanted.iter().any(|subject| subject.level() == *level))
                .map(|(id, _)| *id)
                .collect::<Vec<_>>();
            let start =
                wanted.into_iter().filter(|subject| !followed.iter().any(|(_, level)| subject.level() == *level));
            (stop, start.collect::<Vec<_>>())
        };
        self.change(connection, stop, start)
    }

    /// Each start's items are taken from before the request goes, since they can come before its reply.
    fn change(&self, connection: &Connection, stop: Vec<u64>, start: Vec<Subject>) -> Result<Vec<Refused>> {
        if stop.is_empty() && start.is_empty() {
            return Ok(Vec::new());
        }
        let next_id = || self.connection.next_id.fetch_add(1, Ordering::Relaxed);
        let start_of = |subject| Start::new(next_id(), subject);
        let starts = start.into_iter().map(start_of).collect::<Vec<_>>();
        let started = starts.iter().map(|start| (start.subscription_id, start.subject.level())).collect::<Vec<_>>();
        {
            let mut channels = self.connection.subscriptions.lock();
            if !channels.senders.contains_key(&self.channel) {
                return Err(ClientError::Disconnected);
            }
            for id in &stop {
                channels.of.remove(id);
            }
            for (id, _) in &started {
                channels.of.insert(*id, self.channel);
            }
        }
        self.followed.lock().retain(|(id, _)| !stop.contains(id));
        let asked = connection.call(Subscribe { stop, start: starts });
        let mut channels = self.connection.subscriptions.lock();
        let refused = match asked {
            Ok(Subscribed { refused }) => refused,
            Err(e) => {
                for (id, _) in &started {
                    channels.of.remove(id);
                }
                return Err(e);
            }
        };
        // Ended meanwhile, so nothing it started is followed.
        let going = channels.senders.contains_key(&self.channel);
        let mut ended = Vec::new();
        {
            let mut followed = self.followed.lock();
            for (id, level) in started {
                let started = !refused.iter().any(|refused| refused.subscription_id == id);
                if going && started {
                    followed.push((id, level));
                } else {
                    channels.of.remove(&id);
                    ended.extend(started.then_some(id));
                }
            }
        }
        drop(channels);
        // What ended it told the hub to stop, but that can reach the hub before the start did. Stopping what the hub
        // isn't following costs only a request.
        if !ended.is_empty() {
            let _ = self.connection.send_only(Subscribe { stop: ended, start: Vec::new() }.into_request());
        }
        Ok(refused)
    }
}

impl Connection {
    /// Fails with the hub's refusal, as with `NotFound` for what it doesn't have.
    pub fn follow(&self, subject: Subject) -> Result<Subscription> {
        let (subscription, refused) = self.follow_all(vec![subject])?;
        match refused.into_iter().next() {
            Some(Refused { error, .. }) => Err(error.into()),
            None => Ok(subscription),
        }
    }

    /// The session's own records come first, as a [`SubscriptionItem::Listed`].
    pub fn follow_session(&self, id: &SessionId, from: Seq) -> Result<Subscription> {
        self.follow(Subject::Session { id: id.clone(), from: Some(LogFrom::Seq { seq: from }) })
    }

    pub(super) fn follow_all(&self, subjects: Vec<Subject>) -> Result<(Subscription, Vec<Refused>)> {
        let channel = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, items) = subscription_channel();
        self.inner.subscriptions.lock().senders.insert(channel, sender);
        let changing = Changing { channel, followed: Arc::default(), connection: self.inner.clone() };
        let subscription = Subscription { changing, items };
        let refused = subscription.changing.change(self, Vec::new(), subjects)?;
        Ok((subscription, refused))
    }

    /// Every record and the hub's observations as they stand now, for what reads them once, such as the command line.
    pub fn records(&self) -> Result<Records> {
        let subscription = self.follow(Subject::Hub)?;
        for item in &subscription.items {
            if let SubscriptionItem::Listed(listed) = item
                && let Listed::Hub(records) = *listed
            {
                return Ok(*records);
            }
        }
        Err(ClientError::Disconnected)
    }
}

impl SubscriptionItem {
    pub(super) fn level(&self) -> Option<Level> {
        match self {
            SubscriptionItem::Listed(listed) => match &**listed {
                Listed::Workspace(observations) => Some(Level::Workspace { id: observations.workspace_id.clone() }),
                Listed::Reference(observations) => Some(Level::Reference { reference: observations.reference.clone() }),
                Listed::Hub(_) => Some(Level::Hub),
                Listed::Session(records) => Some(Level::Session { id: records.session_id.clone() }),
                Listed::Proposal(listed) => Some(Level::Proposal { id: listed.id.clone() }),
                Listed::Unknown => None,
            },
            SubscriptionItem::Notice(notice) => notice.level(),
            SubscriptionItem::Event(_)
            | SubscriptionItem::Tail(_)
            | SubscriptionItem::Delta(_)
            | SubscriptionItem::Terminal(_)
            | SubscriptionItem::TerminalPicture(_) => None,
        }
    }
}

pub(super) fn fell_behind(inner: &Inner, channel: u64) {
    // Marked first, so its reader never sees the channel close without knowing why. Ending it closes the channel once
    // what's in it has been read.
    inner.lagged.lock().insert(channel);
    let ids = inner.subscriptions.lock().end(channel);
    if !ids.is_empty() {
        let _ = inner.send_only(ClientRequest::Subscribe(Subscribe { stop: ids, start: Vec::new() }));
    }
}
