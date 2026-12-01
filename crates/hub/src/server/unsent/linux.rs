use std::io;

use socket2::SockRef;
use tokio::net::TcpStream;

/// What's sent and not yet acknowledged doesn't count, so a fast link is kept as full as before.
pub(in crate::server) fn set_most_unsent(stream: &TcpStream, bytes: u32) -> io::Result<()> {
    SockRef::from(stream).set_tcp_notsent_lowat(bytes)
}

#[cfg(test)]
pub(in crate::server) fn most_unsent(stream: &TcpStream) -> io::Result<u32> {
    SockRef::from(stream).tcp_notsent_lowat()
}
