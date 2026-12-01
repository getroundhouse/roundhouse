//! A hub as a test holds it, connected to as it's told to, such as a client on the hub's machine does.

use std::time::Duration;

use super::Hub;
use crate::Connection;
use crate::link::{Connect, Link, Lost, Refused, Waits};

/// The hub that `connect` reaches as a view holds it, for a test of what a view opens from it against a real hub, with the link
/// that connects to it, which it holds so it goes on connecting for as long as this is held. It connects as the
/// command line does, with no device.
pub struct OnHub {
    _link: Link<Via>,
    hub: Hub,
}

impl OnHub {
    /// Starts connecting, returning at once. The hub has caught up once [`Hub::caught_up`] says so. A connection that
    /// goes, as when a test restarts the hub, is tried again within a tenth of a second, so a test doesn't sit through
    /// every client's waits.
    pub fn connect(connect: impl FnMut() -> crate::Result<Connection> + Send + 'static) -> OnHub {
        let waits = Waits::retrying(Duration::from_millis(20), Duration::from_millis(100));
        let link = Link::start_waiting(Via(Box::new(connect)), waits);
        let hub = link.hub();
        OnHub { _link: link, hub }
    }

    pub fn hub(&self) -> &Hub {
        &self.hub
    }
}

/// Connects as it's told to, saying why it can't as text.
struct Via(Box<dyn FnMut() -> crate::Result<Connection> + Send>);

impl Connect for Via {
    type With = ();
    type Failure = String;

    fn connect(&mut self) -> Result<(Connection, ()), Refused<String>> {
        (self.0)().map(|connection| (connection, ())).map_err(|e| Refused::by(&e, e.to_string()))
    }

    fn lost(&self, lost: &Lost) -> String {
        lost.to_string()
    }
}
