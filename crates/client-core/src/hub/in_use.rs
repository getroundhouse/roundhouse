//! Whether someone could be working in this client, which the hub hears on each connection, so a hub that updates
//! itself holds back while they could be.

use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::admin::ClientInUse;

use crate::Connection;

/// In use until told otherwise, as the hub takes each connection to be until it hears.
pub(crate) struct InUse(Arc<Shared>);

struct Shared {
    now: Mutex<Now>,
    /// Held across each send, so they reach the hub in turn, each saying whatever's newest as it goes rather than what
    /// started it.
    sending: Mutex<()>,
}

struct Now {
    in_use: bool,
    connection: Option<Connection>,
}

impl InUse {
    pub(crate) fn new() -> InUse {
        InUse(Arc::new(Shared { now: Mutex::new(Now { in_use: true, connection: None }), sending: Mutex::new(()) }))
    }

    /// Says so on `connection` only if it isn't in use, since the hub takes a new connection to be.
    pub(crate) fn connected(&self, connection: &Connection) {
        let mut now = self.0.now.lock();
        now.connection = Some(connection.clone());
        if !now.in_use {
            self.send(connection);
        }
    }

    pub(crate) fn set(&self, in_use: bool) {
        let mut now = self.0.now.lock();
        if std::mem::replace(&mut now.in_use, in_use) == in_use {
            return;
        }
        if let Some(connection) = &now.connection {
            self.send(connection);
        }
    }

    fn send(&self, connection: &Connection) {
        let shared = Arc::clone(&self.0);
        // Its reply says nothing, and a hub from before this refuses it, which changes nothing either. One lost with
        // its connection is said again on the next.
        drop(connection.start(move |connection| {
            let _in_turn = shared.sending.lock();
            let in_use = shared.now.lock().in_use;
            connection.call(ClientInUse { in_use })
        }));
    }
}
