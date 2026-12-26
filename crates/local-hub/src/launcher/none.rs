use std::io;

use protocol::paths::{DaemonFiles, Paths};

/// Only a Mac's release ships a launcher.
pub(crate) fn start(_paths: &Paths, _copy: &DaemonFiles) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
