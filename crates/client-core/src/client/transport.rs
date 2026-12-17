use std::io::{self, Read, Write};

use protocol::client::subscriptions::Subscribe;
use protocol::rpc::{Route, Subscription};

type FeedItem = <Subscribe as Subscription>::Item;

/// Goes at client protocol 7. Clients on 6 negotiate separate calls, feeds and Projects through Hello.
pub trait Streams: Send + Sync {
    /// Only authenticated transports with a runtime offer the service. Build the link
    /// after hello tells us whether the peer also agreed to Zstandard frames.
    fn projects(&self) -> Option<Box<dyn FnOnce(bool) -> super::ProjectLink + '_>> {
        None
    }

    /// Start receiving subscriptions once hello has agreed on streams. False rejects an unexpected frame.
    fn follow(&self, take: Box<dyn Fn(FeedItem) -> bool + Send + Sync>) -> io::Result<()>;

    fn call(
        &self,
        request: &[u8],
        route: Route,
        progress: Option<&mut crate::diagnostics::Progress>,
    ) -> super::Result<Vec<u8>>;
}

/// A stream another crate supplies, as `client-dial` does over iroh, so only a client that dials needs what dialing
/// takes.
pub trait Ends: Send + Sync {
    /// Has to end what's reading it, and may be called again once it's closed.
    fn end(&self);

    /// A stable, authenticated identity for retrying a prepared call on a new connection.
    /// Without one, the call belongs to this connection alone.
    fn hub_key(&self) -> Option<String> {
        None
    }

    /// The key this client dialed as, which the hub admitted it by, and so the device it's on. A transport that dials
    /// by no key has none, and its client is on no device.
    fn client_key(&self) -> Option<String> {
        None
    }

    fn network(&self) -> Option<crate::diagnostics::Network> {
        None
    }

    fn streams(&self) -> Option<&dyn Streams> {
        None
    }

    /// Whether the hub is on this machine, which a transport to another's says it isn't. Each says, since neither is a
    /// better guess.
    fn on_this_machine(&self) -> bool;

    /// Whether the hub has gone by `deadline`, which a client that asked it to stop waits on once the connection has
    /// closed, for a transport whose connection closes before the hub is done, as an endpoint's does.
    fn hub_has_gone(&self, _deadline: std::time::Instant) -> bool {
        true
    }
}

pub struct Transport {
    /// Read by one thread, which blocks until the hub sends something.
    pub(super) reader: Box<dyn Read + Send>,
    /// Writes a whole frame, or fails once the hub has gone.
    pub(super) writer: Box<dyn Write + Send>,
    pub(super) closer: Closer,
}

impl Transport {
    pub fn new(
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
        ends: impl Ends + 'static,
    ) -> Transport {
        Transport { reader: Box::new(reader), writer: Box::new(writer), closer: Closer(Box::new(ends)) }
    }
}

#[cfg(any(test, feature = "testing"))]
impl Transport {
    /// What it reads and what it writes, apart, for a test that writes the protocol's lines as they are, as a client of
    /// another version would. The connection stays open as long as the [`Open`] is held.
    pub fn into_parts(self) -> (Box<dyn Read + Send>, Box<dyn Write + Send>, Open) {
        (self.reader, self.writer, Open(self.closer))
    }
}

/// Holds open a connection taken apart by [`Transport::into_parts`].
#[cfg(any(test, feature = "testing"))]
pub struct Open(#[expect(dead_code, reason = "held only to close the connection as it's dropped")] Closer);

/// Ends the connection when dropped, which also ends the reader's wait on it.
pub(super) struct Closer(pub(super) Box<dyn Ends>);

impl Closer {
    pub(super) fn hub_key(&self) -> Option<String> {
        self.0.hub_key()
    }

    pub(super) fn client_key(&self) -> Option<String> {
        self.0.client_key()
    }

    pub(crate) fn network(&self) -> Option<crate::diagnostics::Network> {
        self.0.network()
    }

    pub(super) fn streams(&self) -> Option<&dyn Streams> {
        self.0.streams()
    }

    /// Whether the hub is on this machine.
    pub(super) fn is_local(&self) -> bool {
        self.0.on_this_machine()
    }

    pub(super) fn hub_has_gone(&self, deadline: std::time::Instant) -> bool {
        self.0.hub_has_gone(deadline)
    }

    pub(super) fn close(&self) {
        self.0.end();
    }
}

impl Drop for Closer {
    fn drop(&mut self) {
        self.close();
    }
}
