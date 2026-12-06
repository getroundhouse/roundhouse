use protocol::paths::Paths;
use std::io;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use client_core::Result;

use super::{Manager, launchd};
use crate::connecting::once_listening;

/// Long, since a hub that migrates a large database as it starts can take a while.
const STARTING: Duration = Duration::from_secs(30);

/// What `launchctl` exits with when launchd has no such job loaded, as once someone has booted it out.
const NOT_LOADED: i32 = 113;

impl Manager {
    /// Waits for the hub to listen. Only a manager that [`Manager::starts_for_anyone`] can, and a running service is
    /// left as it is.
    pub fn start(self, paths: &Paths) -> Result<()> {
        match self {
            Manager::Launchd => kickstart(STARTING)?,
            Manager::Systemd => {
                let how = format!("start the hub's service with \"{}\"", self.start_command());
                return Err(io::Error::new(io::ErrorKind::Unsupported, how).into());
            }
        }
        once_listening(STARTING, || crate::admin(paths)).map(drop)
    }
}

/// Has `launchctl` start the hub's service, waiting at most `for_up_to`, after which it leaves `launchctl` to finish or
/// not by itself.
fn kickstart(for_up_to: Duration) -> io::Result<()> {
    let mut command = Command::new("launchctl");
    command.args(["kickstart", launchd::TARGET]).stdin(Stdio::null());
    let (done, finished) = mpsc::channel();
    std::thread::spawn(move || drop(done.send(command.output())));
    let output = finished.recv_timeout(for_up_to).map_err(|_| {
        let waited = for_up_to.as_secs();
        io::Error::new(io::ErrorKind::TimedOut, format!("launchctl didn't start the hub's service in {waited} seconds"))
    })??;
    if output.status.success() {
        return Ok(());
    }
    Err(kickstart_failed(output.status.code(), &output.stderr))
}

/// Why `launchctl kickstart` didn't start the hub's service, from what it exited with and what it said.
fn kickstart_failed(code: Option<i32>, stderr: &[u8]) -> io::Error {
    if code == Some(NOT_LOADED) {
        let how = format!(
            "launchd has the hub's service unloaded. An administrator can load it again with \"sudo launchctl \
             bootstrap system {}\"",
            launchd::PLIST
        );
        return io::Error::new(io::ErrorKind::NotFound, how);
    }
    let says = String::from_utf8_lossy(stderr);
    io::Error::other(format!("launchctl kickstart {} failed: {}", launchd::TARGET, says.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[spec_link::spec("updates/no-hub.md", "start-starts-the-hub-and-the-app-connects-once-the-hub-is-listening")]
    #[test]
    fn a_service_launchd_has_unloaded_is_said_with_the_command_that_loads_it_again() {
        let unloaded = kickstart_failed(Some(NOT_LOADED), b"Could not find service").to_string();

        assert_eq!(
            unloaded,
            "launchd has the hub's service unloaded. An administrator can load it again with \"sudo launchctl \
             bootstrap system /Library/LaunchDaemons/dev.getroundhouse.hub.plist\""
        );
    }

    #[spec_link::spec(
        "updates/no-hub.md",
        "start-starts-the-hub-and-the-app-connects-once-the-hub-is-listening",
        unconfirmed
    )]
    #[test]
    fn launchctl_failing_otherwise_is_said_with_what_it_said() {
        let other = kickstart_failed(Some(1), b"Operation not permitted\n").to_string();

        assert_eq!(other, "launchctl kickstart system/dev.getroundhouse.hub failed: Operation not permitted");
    }
}
