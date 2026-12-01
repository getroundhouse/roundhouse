use std::io;

use tokio::net::TcpStream;

/// Sets nothing, since Windows holds about 64 KiB by itself. Sizing `SO_SNDBUF` from the ideal send backlog held no
/// less, and a smaller fixed one would turn off Windows' own sizing of the buffer.
#[expect(clippy::unnecessary_wraps, reason = "it takes the place of macOS's and Linux's, which can fail")]
pub(in crate::server) fn set_most_unsent(_stream: &TcpStream, _bytes: u32) -> io::Result<()> {
    Ok(())
}
