//! Attaches this process's input and output to a worker an earlier build left listening on a socket. This goes at the
//! next break of the worker protocol, as `docs/decisions/hub-speaks-previous-version.md` says.

use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;

/// Once stdin ends, what the worker still sends, such as what its agents said as they stopped, is copied on.
pub fn attach(socket: &Path) -> io::Result<()> {
    let stream = UnixStream::connect(socket)?;
    let mut to_worker = stream.try_clone()?;
    // On a thread of its own, since reading stdin blocks. It's left behind once the worker has closed the connection.
    std::thread::spawn(move || {
        let _ = relay(&mut io::stdin().lock(), &mut to_worker);
        let _ = to_worker.shutdown(Shutdown::Write);
    });
    relay(&mut &stream, &mut io::stdout().lock())
}

/// Copies from `from` to `to` until `from` ends, rather than with `io::copy`, which on Linux splices when either end is
/// a pipe, and a splice from a socket into a pipe holds the pipe's lock while it waits on the socket, so the hub
/// couldn't read a reply already in the pipe.
fn relay(from: &mut impl Read, to: &mut impl Write) -> io::Result<()> {
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(read) => {
                to.write_all(&buffer[..read])?;
                to.flush()?;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}
