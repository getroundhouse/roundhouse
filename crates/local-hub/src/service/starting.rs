use std::io;
use std::time::Duration;

use client_core::Result;
use protocol::paths::Paths;
use tokio::runtime::Handle;

use super::{Manager, launchd};
use crate::connecting::once_listening;
use crate::launchctl::{self, KickstartError};

/// Long, since a hub that migrates a large database as it starts can take a while.
const STARTING: Duration = Duration::from_secs(30);

impl Manager {
    /// Waits for the hub to listen. Only a manager that [`Manager::starts_for_anyone`] can, and a running service is
    /// left as it is.
    pub fn start(self, runtime: &Handle, paths: &Paths) -> Result<()> {
        match self {
            Manager::Launchd => kickstart(STARTING)?,
            Manager::Systemd => {
                let how = format!("start the hub's service with \"{}\"", self.start_command());
                return Err(io::Error::new(io::ErrorKind::Unsupported, how).into());
            }
        }
        once_listening(STARTING, || crate::connect_running(runtime, paths, "cli")).map(drop)
    }
}

fn kickstart(for_up_to: Duration) -> io::Result<()> {
    launchctl::kickstart(launchd::TARGET, for_up_to).map_err(|error| match error {
        KickstartError::NotLoaded(_) => {
            let how = format!(
                "launchd has the hub's service unloaded. An administrator can load it again with \"sudo launchctl \
                 bootstrap system {}\"",
                launchd::PLIST
            );
            io::Error::new(io::ErrorKind::NotFound, how)
        }
        KickstartError::TimedOut { .. } => io::Error::new(io::ErrorKind::TimedOut, error),
        KickstartError::Failed(..) | KickstartError::Unrun(_) => io::Error::other(error),
    })
}
