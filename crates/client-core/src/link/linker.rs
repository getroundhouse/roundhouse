use std::sync::Arc;
use std::time::Instant;

use super::handle::{Ask, Shared};
use super::{Connect, LinkState, Lost, Refused, Waits};
use crate::{Connection, RecordsFeed};

pub(super) struct Linker<C: Connect> {
    connect: C,
    shared: Arc<Shared<C>>,
    asks: flume::Receiver<Ask<C>>,
    #[cfg(test)]
    sync: flume::Receiver<flume::Sender<()>>,
    waits: Waits,
    /// Listened to on the app's behalf, telling it of each change.
    feed: Option<RecordsFeed>,
    /// In a row since a connection last caught up, or since the app asked to connect.
    failures: u32,
}

enum Stand<F> {
    /// Caught up once `catching_up_until` is `None`.
    Connected { connection: Connection, catching_up_until: Option<Instant> },
    /// The next try is at `until`.
    Waiting { until: Instant, failure: F },
    /// The last try failed in a way only a person can fix.
    Stopped,
}

enum Woke<C: Connect> {
    Asked(Ask<C>),
    #[cfg(test)]
    Sync(flume::Sender<()>),
    Feed,
    Due,
    Gone,
}

impl<C: Connect> Linker<C> {
    pub(super) fn new(
        connect: C,
        shared: Arc<Shared<C>>,
        asks: flume::Receiver<Ask<C>>,
        waits: Waits,
        #[cfg(test)] sync: flume::Receiver<flume::Sender<()>>,
    ) -> Self {
        Linker {
            connect,
            shared,
            asks,
            #[cfg(test)]
            sync,
            waits,
            feed: None,
            failures: 0,
        }
    }

    pub(super) fn lost(&self, lost: &Lost) -> C::Failure {
        self.connect.lost(lost)
    }

    pub(super) fn run(mut self) {
        let mut stand = self.try_now(None);
        loop {
            let deadline = match &stand {
                Stand::Connected { catching_up_until, .. } => *catching_up_until,
                Stand::Waiting { until, .. } => Some(*until),
                Stand::Stopped => None,
            };
            stand = match self.next(&stand, deadline) {
                Woke::Asked(ask) => {
                    #[cfg(any(test, feature = "testing"))]
                    self.shared.kept.until_asks_let_go();
                    // Asked to connect again, it doesn't trust the connection it has, which may have gone without a
                    // word, as a phone's does while it sleeps. Stopping a hub may need its connection.
                    if !matches!(ask, Ask::After(_)) {
                        let_go(stand);
                    }
                    self.asked(ask)
                }
                #[cfg(test)]
                Woke::Sync(done) => self.sync_for_test(stand, deadline, &done),
                Woke::Feed => self.feed_changed(stand),
                Woke::Due => self.due(stand),
                Woke::Gone => {
                    self.shared.kept.let_go();
                    return;
                }
            };
        }
    }

    #[cfg(test)]
    fn sync_for_test(
        &mut self,
        mut stand: Stand<C::Failure>,
        deadline: Option<Instant>,
        done: &flume::Sender<()>,
    ) -> Stand<C::Failure> {
        if self.feed.as_ref().is_some_and(|feed| feed.changed().try_recv().is_ok()) {
            stand = self.feed_changed(stand);
        }
        if deadline.is_some_and(|due| Instant::now() >= due) {
            stand = self.due(stand);
        }
        let _ = done.send(());
        stand
    }

    #[cfg(test)]
    fn select_sync<'a>(linker: &'a Self, selector: flume::Selector<'a, Woke<C>>) -> flume::Selector<'a, Woke<C>> {
        selector.recv(&linker.sync, |sync| sync.map_or(Woke::Gone, Woke::Sync))
    }

    #[cfg(not(test))]
    fn select_sync<'a>(_linker: &'a Self, selector: flume::Selector<'a, Woke<C>>) -> flume::Selector<'a, Woke<C>> {
        selector
    }

    fn next(&self, stand: &Stand<C::Failure>, deadline: Option<Instant>) -> Woke<C> {
        let selector = flume::Selector::new().recv(&self.asks, |ask| ask.map_or(Woke::Gone, Woke::Asked));
        let selector = Self::select_sync(self, selector);
        let selector = match &self.feed {
            Some(feed) => selector.recv(feed.changed(), |_| Woke::Feed),
            None => selector,
        };
        let selector = if let Stand::Connected { connection, .. } = stand
            && let Some(closed) = connection.application_closed()
        {
            selector.recv(closed, |_| Woke::Feed)
        } else {
            selector
        };
        match deadline {
            Some(deadline) => selector.wait_deadline(deadline).unwrap_or(Woke::Due),
            None => selector.wait(),
        }
    }

    fn asked(&mut self, ask: Ask<C>) -> Stand<C::Failure> {
        self.failures = 0;
        match ask {
            Ask::Now => self.try_now(None),
            Ask::With(connect) => {
                self.connect = connect;
                self.try_now(None)
            }
            Ask::After(first) => {
                self.set(LinkState::Connecting(None));
                let result = first(&mut self.connect);
                if let Some(previous) = self.shared.kept.let_go().filter(|c| c.application_client().is_some()) {
                    previous.disconnect();
                }
                match result {
                    Ok(()) => self.try_now(None),
                    Err(failure) => self.failed(Refused::for_a_person(failure)),
                }
            }
        }
    }

    fn due(&mut self, stand: Stand<C::Failure>) -> Stand<C::Failure> {
        match stand {
            Stand::Waiting { failure, .. } => self.try_now(Some(failure)),
            Stand::Connected { connection, .. } => self.given_up(&connection, &Lost::CatchingUp),
            Stand::Stopped => Stand::Stopped,
        }
    }

    fn try_now(&mut self, after: Option<C::Failure>) -> Stand<C::Failure> {
        self.set(LinkState::Connecting(after));
        let tried = self.connect.connect();
        // What was asked while it tried, such as to connect another way, outdates it.
        if let Ok(ask) = self.asks.try_recv() {
            if let Ok((connection, _)) = tried {
                connection.disconnect();
            }
            return self.asked(ask);
        }
        match tried {
            Ok((connection, with)) => self.connected(connection, with),
            Err(refused) => {
                // A revoked key can be refused before another connection reaches the view.
                if refused.unauthorized {
                    self.shared.kept.forget_lists();
                }
                self.failed(refused)
            }
        }
    }

    fn connected(&mut self, connection: Connection, with: C::With) -> Stand<C::Failure> {
        // A final notification from the previous feed cannot make a different connection ready.
        self.feed = self.shared.kept.connected(&connection);
        *self.shared.connected.lock() = Some(with);
        self.set(LinkState::CatchingUp);
        Stand::Connected { connection, catching_up_until: Some(Instant::now() + self.waits.catch_up()) }
    }

    fn failed(&mut self, refused: Refused<C::Failure>) -> Stand<C::Failure> {
        if !refused.again {
            self.set(LinkState::Stopped(refused.failure));
            return Stand::Stopped;
        }
        let wait = self.waits.before_try(self.failures);
        self.failures = self.failures.saturating_add(1);
        self.set(LinkState::Waiting(refused.failure.clone()));
        Stand::Waiting { until: Instant::now() + wait, failure: refused.failure }
    }

    /// Closes `connection`, so nothing waits on a reply that may never come, such as the feed, which couldn't take
    /// the next connection until then.
    fn given_up(&mut self, connection: &Connection, lost: &Lost) -> Stand<C::Failure> {
        connection.disconnect();
        self.failed(lost.refusal(self.connect.lost(lost)))
    }

    fn feed_changed(&mut self, stand: Stand<C::Failure>) -> Stand<C::Failure> {
        let stand = self.connection_says(stand);
        self.shared.tell();
        stand
    }

    fn connection_says(&mut self, stand: Stand<C::Failure>) -> Stand<C::Failure> {
        let errors = self.feed.as_ref().map_or_default(RecordsFeed::take_errors);
        // The close and the records feed can wake us in either order.
        let Stand::Connected { connection, catching_up_until } = stand else { return stand };
        let connected = self.feed.as_ref().is_some_and(RecordsFeed::connected);
        let disconnected = connection.is_disconnected();
        if disconnected && let Some(error) = connection.take_application_failure() {
            return self.given_up(&connection, &Lost::Application(error));
        }
        if connected && !disconnected {
            if catching_up_until.is_some() {
                self.failures = 0;
                self.set_caught_up(Some(connection.clone()));
                self.set(LinkState::Ready);
            }
            self.shared.errors.lock().extend(errors);
            return Stand::Connected { connection, catching_up_until: None };
        }
        if let Some(error) = errors.into_iter().next() {
            return self.given_up(&connection, &Lost::Following(error));
        }
        // A connection that caught up and isn't now has gone, as has one that closed while it caught up. Anything else
        // the feed says while a new one catches up, such as the last one going, is no reason to drop it.
        if catching_up_until.is_none() || disconnected {
            connection.disconnect();
            return self.try_now(None);
        }
        Stand::Connected { connection, catching_up_until }
    }

    /// Set before the state that says so.
    fn set_caught_up(&self, ready: Option<Connection>) {
        self.shared.kept.set_ready(ready);
    }

    fn set(&self, state: LinkState<C::Failure>) {
        if !state.is_ready() {
            self.set_caught_up(None);
        }
        *self.shared.state.lock() = state;
        self.shared.tell();
    }
}

fn let_go<F>(stand: Stand<F>) {
    if let Stand::Connected { connection, .. } = stand {
        connection.disconnect();
    }
}
