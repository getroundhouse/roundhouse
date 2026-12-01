//! The byte stream under a connection: a Unix socket, or what another crate supplies, to a hub on this machine, or TLS over TCP to one elsewhere.
//! Either way, one thread reads while others write.

use super::stream::Stream;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::Path;

/// What ends a connection that isn't a socket's or TLS's, which another crate supplies when it dials the hub on this
/// machine another way, as `client-dial` does over iroh, since a client everywhere uses this crate and none but those that
/// dial need what that takes.
pub trait Ends: Send + Sync {
    /// Closes the connection, which ends what's reading it. Called again if it's closed already.
    fn end(&self);

    /// Whether the hub is on this machine, which a transport to another's says it isn't.
    fn on_this_machine(&self) -> bool {
        true
    }

    /// Whether the hub has gone by `deadline`, which a client that asked it to stop waits on once the connection has
    /// closed, for a transport whose connection closes before the hub is done, as an endpoint's does. A socket's closes
    /// as the hub's process ends.
    fn hub_has_gone(&self, _deadline: std::time::Instant) -> bool {
        true
    }
}

/// The bytes between a client and its hub, which `Connection::over` carries a connection on.
pub struct Transport {
    /// Read by one thread, which blocks until the hub sends something.
    pub(super) reader: Box<dyn Read + Send>,
    /// Writes a whole frame, or fails once the hub has gone.
    pub(super) writer: Box<dyn Write + Send>,
    pub(super) closer: Closer,
}

impl Transport {
    /// A hub on this machine reached as `ends` says, which is read with `reader` and written with `writer`.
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

/// Shuts the socket down when dropped, which also ends the reader's wait on it.
pub(super) struct Closer(Socket);

enum Socket {
    Local(Stream),
    Other(Box<dyn Ends>),
    Tcp(TcpStream),
}

impl Closer {
    pub(super) fn tcp(stream: TcpStream) -> Closer {
        Closer(Socket::Tcp(stream))
    }

    /// Whether it's the socket of a hub on this machine.
    pub(super) fn is_local(&self) -> bool {
        match &self.0 {
            Socket::Local(_) => true,
            Socket::Other(ends) => ends.on_this_machine(),
            Socket::Tcp(_) => false,
        }
    }

    /// Whether the hub has gone by `deadline`, once the connection has closed, as [`Ends::hub_has_gone`] says.
    pub(super) fn hub_has_gone(&self, deadline: std::time::Instant) -> bool {
        match &self.0 {
            Socket::Other(ends) => ends.hub_has_gone(deadline),
            Socket::Local(_) | Socket::Tcp(_) => true,
        }
    }

    pub(super) fn close(&self) {
        let _ = match &self.0 {
            Socket::Local(stream) => stream.shutdown(Shutdown::Both),
            Socket::Other(ends) => {
                ends.end();
                return;
            }
            Socket::Tcp(stream) => stream.shutdown(Shutdown::Both),
        };
    }
}

impl Drop for Closer {
    fn drop(&mut self) {
        self.close();
    }
}
