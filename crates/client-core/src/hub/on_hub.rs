use std::time::Duration;

use super::Hub;
use crate::Connection;
use crate::link::{Connect, Link, Lost, Refused, Waits};

/// A link to a real hub, for a test. It goes on connecting while it's held, with no device, as the command line does.
pub struct OnHub {
    link: Link<Via>,
    hub: Hub,
}

impl OnHub {
    /// Returns at once. A connection that goes, as when a test restarts the hub, is tried again quickly, so a test
    /// doesn't sit through every client's waits.
    pub fn connect(connect: impl FnMut() -> crate::Result<Connection> + Send + 'static) -> OnHub {
        let waits = Waits::retrying(Duration::from_millis(20), Duration::from_millis(100));
        let link = Link::start_waiting(Via(Box::new(connect)), waits);
        let hub = link.hub();
        OnHub { link, hub }
    }

    /// Drops the current connection and starts another. The hub's round changes when it catches up.
    pub fn reconnect(&self) {
        self.link.connect_now();
    }

    pub fn hub(&self) -> &Hub {
        &self.hub
    }
}

struct Via(Box<dyn FnMut() -> crate::Result<Connection> + Send>);

impl Connect for Via {
    type Failure = String;
    type With = ();

    fn connect(&mut self) -> Result<(Connection, ()), Refused<String>> {
        (self.0)().map(|connection| (connection, ())).map_err(|e| Refused::by(&e, e.to_string()))
    }

    fn lost(&self, lost: &Lost) -> String {
        lost.to_string()
    }
}
