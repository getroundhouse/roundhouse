use super::stream::Stream;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::Path;

/// What ends a connection another crate dials, as `local-hub` does over iroh, since only clients that start a hub on
/// their own machine need what that takes.
pub trait Ends: Send + Sync {
    /// Has to end what's reading it, and may be called again once it's closed.
    fn end(&self);

    /// For a transport whose connection closes before the hub is done, as an endpoint's does. A socket's closes as the
    /// hub's process ends.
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

    pub(super) fn is_local(&self) -> bool {
        matches!(self.0, Socket::Local(_) | Socket::Other(_))
    }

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
