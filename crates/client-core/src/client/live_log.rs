//! A session's log item by item, for whatever has to see every item rather than the log as it stands, such as reading
//! replies out as they come.

use std::collections::VecDeque;

use parking_lot::Mutex;
use protocol::event::SessionEvent;
use protocol::model::{Seq, Session, SessionId};
use protocol::tail::{StreamDelta, Tail};

use super::follow::{Carried, Following, Source};
use super::{Connection, Result, Subscription, SubscriptionItem};

#[derive(Clone, Debug, PartialEq)]
pub enum LiveItem {
    /// An event recorded before the subscription first caught up, which isn't live.
    Before(Box<SessionEvent>),
    /// The tail, as the hub sent it once it had caught up, the first time, and again when it rewrote it. What comes
    /// after the first is live.
    Tail(Box<Tail>),
    /// An event recorded once it had caught up.
    Event(Box<SessionEvent>),
    Delta(Box<StreamDelta>),
}

#[derive(Default)]
struct Items {
    items: VecDeque<LiveItem>,
    caught_up: bool,
}

/// Carries on from where it got to on a new connection.
#[derive(Clone)]
pub struct LiveLog {
    follow: Following<Items>,
}

impl LiveLog {
    /// Follows `session`'s events from the one after its last as it's recorded here, on `connection`, or on the first
    /// its [`Hub`](crate::Hub) carries it on to.
    pub(crate) fn start(connection: Option<&Connection>, session: &Session) -> Self {
        let source = LiveSource { id: session.id.clone(), next: session.last_seq.next() };
        let follow = Following::start(connection, Items::default(), move || source);
        follow.wake();
        Self { follow }
    }

    /// It holds one signal at a time.
    pub fn changed(&self) -> &flume::Receiver<()> {
        &self.follow.changed
    }

    pub fn take(&self) -> Vec<LiveItem> {
        self.follow.quietly(|held| held.items.drain(..).collect())
    }

    pub(crate) fn carried(&self) -> Box<dyn Carried> {
        Box::new(self.follow.giver())
    }
}

struct LiveSource {
    id: SessionId,
    next: Seq,
}

impl Source for LiveSource {
    type Held = Items;

    fn resume(&mut self, connection: &Connection, _: &Mutex<Items>) -> Result<Subscription> {
        connection.follow_session(&self.id, self.next)
    }

    fn apply(&mut self, _: &Connection, held: &Mutex<Items>, item: SubscriptionItem) -> Result<bool> {
        let mut held = held.lock();
        let item = match item {
            SubscriptionItem::Event(event) => {
                self.next = self.next.max(event.seq.next());
                if held.caught_up { LiveItem::Event(event) } else { LiveItem::Before(event) }
            }
            SubscriptionItem::Tail(tail) => {
                held.caught_up = true;
                LiveItem::Tail(Box::new(tail))
            }
            SubscriptionItem::Delta(delta) => LiveItem::Delta(Box::new(delta)),
            // The session's own records, which an open session keeps, as `OpenSession` says.
            SubscriptionItem::Listed(_)
            | SubscriptionItem::Notice(_)
            | SubscriptionItem::Terminal(_)
            | SubscriptionItem::TerminalPicture(_) => {
                return Ok(false);
            }
        };
        held.items.push_back(item);
        Ok(true)
    }

    fn asked(&mut self, _: Option<&Connection>, _: &Mutex<Items>, _: &dyn Fn()) -> Result<bool> {
        Ok(false)
    }
}
