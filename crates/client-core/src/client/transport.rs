use super::stream::Stream;
use std::io::{Read, Write};
use std::net::Shutdown;
use std::path::Path;

/// A stream another crate supplies, as `client-dial` does over iroh, so only a client that dials needs what dialing takes.
pub trait Ends: Send + Sync {
    /// Has to end what's reading it, and may be called again once it's closed.
    fn end(&self);

    /// Whether the hub is on this machine, which a transport to another's says it isn't. Each says, since neither is a
    /// better guess.
    fn on_this_machine(&self) -> bool;

    /// Whether the hub has gone by `deadline`, which a client that asked it to stop waits on once the connection has
    /// closed, for a transport whose connection closes before the hub is done, as an endpoint's does. A socket's closes
    /// as the hub's process ends.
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
        Transport { reader: Box::new(reader), writer: Box::new(writer), closer: Closer(Socket::Other(Box::new(ends))) }
    }

    pub(super) fn local(socket: &Path) -> std::io::Result<Transport> {
        let stream = Stream::connect(socket)?;
        Ok(Transport {
            reader: Box::new(stream.try_clone()?),
            closer: Closer(Socket::Local(stream.try_clone()?)),
            writer: Box::new(stream),
        })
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

/// Shuts the socket down when dropped, which also ends the reader's wait on it.
pub(super) struct Closer(Socket);

enum Socket {
    Local(Stream),
    Other(Box<dyn Ends>),
}

impl Closer {
    /// Whether it's the socket of a hub on this machine.
    pub(super) fn is_local(&self) -> bool {
        match &self.0 {
            Socket::Local(_) => true,
            Socket::Other(ends) => ends.on_this_machine(),
        }
    }

    pub(super) fn hub_has_gone(&self, deadline: std::time::Instant) -> bool {
        match &self.0 {
            Socket::Other(ends) => ends.hub_has_gone(deadline),
            Socket::Local(_) => true,
        }
    }

    pub(super) fn close(&self) {
        let _ = match &self.0 {
            Socket::Local(stream) => stream.shutdown(Shutdown::Both),
            Socket::Other(ends) => {
                ends.end();
                return;
            }
        };
    }
}

impl Drop for Closer {
    fn drop(&mut self) {
        self.close();
    }
}
