use std::sync::Arc;
use std::time::Instant;

use flume::{Receiver, Selector};
use rrpc_runtime::reconnect::{self, Event};

use super::handle::{Ask, Shared};
use super::{Connect, LinkState, Lost, Refused, Waits};
use crate::{Connection, RecordsFeed};

pub(super) struct Linker<C: Connect> {
    pub(super) connect: C,
    pub(super) shared: Arc<Shared<C>>,
    pub(super) asks: Receiver<Ask<C>>,
    pub(super) connection: Option<Connection>,
    pub(super) feed: Option<RecordsFeed>,
    #[cfg(test)]
    pub(super) sync: Receiver<flume::Sender<()>>,
    #[cfg(test)]
    pub(super) pending: Option<flume::Sender<()>>,
}

enum Wake<C: Connect> {
    Asked(Ask<C>),
    Changed,
    Due,
    Shutdown,
}

impl<C: Connect> Linker<C> {
    pub(super) fn run(mut self, waits: Waits) {
        reconnect::run(&mut self, waits.catch_up(), |n| waits.before_try(n), Self::dial, Self::wait, Self::publish);
        self.shared.kept.shutdown();
    }

    fn dial(&mut self) -> Event<C::Failure> {
        let attempt = self.connect.connect();
        // A superseded dial can neither publish a connection nor retire the session on a refusal.
        match self.asks.try_recv() {
            Ok(ask) => {
                if let Ok((connection, _)) = attempt {
                    connection.disconnect();
                }
                return self.requested(ask);
            }
            Err(flume::TryRecvError::Disconnected) => return Event::Shutdown,
            Err(flume::TryRecvError::Empty) => {}
        }
        match attempt {
            Ok((connection, with)) => {
                self.feed = self.shared.kept.connected(&connection);
                self.connection = Some(connection);
                *self.shared.connected.lock() = Some(with);
                Event::CatchingUp
            }
            Err(refused) => {
                if refused.unauthorized {
                    self.shared.kept.forget_lists();
                }
                retry(refused)
            }
        }
    }

    fn requested(&mut self, ask: Ask<C>) -> Event<C::Failure> {
        #[cfg(any(test, feature = "testing"))]
        self.shared.kept.until_asks_let_go();
        match ask {
            Ask::Now => {}
            Ask::With(connect) => self.connect = connect,
            Ask::After(first) => {
                // Stopping a hub may need the wire after its session stops admitting commands.
                self.shared.kept.detach();
                self.connection = None;
                self.publish(LinkState::Connecting(None));
                let result = first(&mut self.connect);
                if let Some(previous) = self.shared.kept.let_go().filter(Connection::has_application) {
                    previous.disconnect();
                }
                if let Err(failure) = result {
                    return Event::Stop(failure);
                }
            }
        }
        Event::Requested
    }

    fn wait(&mut self, deadline: Option<Instant>) -> Event<C::Failure> {
        // An application-only connection has no records to time out or make legacy actions available.
        let deadline = deadline.filter(|_| self.connection.is_none() || self.feed.is_some());
        let selector = Selector::new().recv(&self.asks, |ask| ask.map_or(Wake::Shutdown, Wake::Asked));
        let selector = match &self.feed {
            Some(feed) => selector.recv(feed.changed(), |_| Wake::Changed),
            None => selector,
        };
        let selector = match self.connection.as_ref().and_then(Connection::application_closed) {
            Some(closed) => selector.recv(closed, |_| Wake::Changed),
            None => selector,
        };
        #[cfg(test)]
        let selector = {
            // Acknowledge after the driver has handled the pending feed change or elapsed deadline.
            if let Some(done) = self.pending.take() {
                let _ = done.send(());
            }
            selector.recv(&self.sync, |request| {
                let Ok(done) = request else { return Wake::Shutdown };
                self.pending = Some(done);
                if self.feed.as_ref().is_some_and(|feed| feed.changed().try_recv().is_ok()) {
                    return Wake::Changed;
                }
                if deadline.is_some_and(|due| Instant::now() >= due) { Wake::Due } else { Wake::Changed }
            })
        };
        let event = match deadline {
            Some(deadline) => selector.wait_deadline(deadline).unwrap_or(Wake::Due),
            None => selector.wait(),
        };
        match event {
            Wake::Shutdown => Event::Shutdown,
            Wake::Asked(ask) => self.requested(ask),
            Wake::Due if self.connection.is_some() => Event::Retry(self.connect.lost(&Lost::CatchingUp)),
            Wake::Due => Event::RetryDue,
            Wake::Changed => {
                let status = self.status();
                self.shared.tell();
                status
            }
        }
    }

    fn publish(&mut self, state: LinkState<C::Failure>) {
        if !state.is_connected()
            && let Some(previous) = self.connection.take()
        {
            previous.disconnect();
        }
        self.shared.kept.set_ready(if state.is_ready() { self.connection.clone() } else { None });
        *self.shared.state.lock() = state;
        self.shared.tell();
    }

    fn status(&self) -> Event<C::Failure> {
        let errors = self.feed.as_ref().map_or_default(RecordsFeed::take_errors);
        // The close and the records feed can wake us in either order.
        let Some(connection) = &self.connection else {
            return Event::Closed;
        };
        let disconnected = connection.is_disconnected();
        let failed = |lost: Lost| retry(lost.refusal(self.connect.lost(&lost)));
        if disconnected && let Some(error) = connection.take_application_failure() {
            return failed(Lost::Application(error));
        }
        if !disconnected && self.feed.as_ref().is_some_and(RecordsFeed::connected) {
            self.shared.errors.lock().extend(errors);
            return Event::Ready;
        }
        if let Some(error) = errors.into_iter().next() {
            return failed(Lost::Following(error));
        }
        if disconnected { Event::Closed } else { Event::Pending }
    }
}

fn retry<F>(refused: Refused<F>) -> Event<F> {
    if refused.again { Event::Retry(refused.failure) } else { Event::Stop(refused.failure) }
}
