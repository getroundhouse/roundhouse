//! Starting a stopped service's hub, which only a person asks for: a client never starts one by itself.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use client_core::{HubAdmin, Result};

use super::{Manager, launchd};
use crate::connecting::once_listening;

/// How long a service's hub has to start listening once its service manager starts it, which a hub that migrates a
/// large database as it starts can take a while to, as `roundhouse hub install` allows.
const STARTING: Duration = Duration::from_secs(30);

/// What `launchctl` exits with when launchd has no such job loaded, as once someone has booted it out.
const NOT_LOADED: i32 = 113;

impl Manager {
    /// Has the service manager start its stopped service, and waits for the hub to listen at `socket`. Only one that
    /// [`Manager::starts_for_anyone`] can, and asking a running service to start does nothing.
    pub fn start(self, socket: &Path) -> Result<()> {
        match self {
            Manager::Launchd => kickstart(STARTING)?,
            Manager::Systemd => {
                let how = format!("start the hub's service with \"{}\"", self.start_command());
                return Err(io::Error::new(io::ErrorKind::Unsupported, how).into());
            }
        }
        once_listening(STARTING, || HubAdmin::connect(socket)).map(drop)
    }
}

/// Has launchd start the launch daemon, which it does for anyone, as `docs/reference/launchd.md` says. One it hasn't
/// loaded only an administrator can load again, which this says how to. Waits for `launchctl` for up to `for_up_to`,
/// then says it couldn't start the hub, and leaves `launchctl` to finish or not by itself.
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
    if output.status.code() == Some(NOT_LOADED) {
        let how = format!(
            "launchd has the hub's service unloaded. An administrator can load it again with \"sudo launchctl \
             bootstrap system {}\"",
            launchd::PLIST
        );
        return Err(io::Error::new(io::ErrorKind::NotFound, how));
    }
    let says = String::from_utf8_lossy(&output.stderr);
    Err(io::Error::other(format!("launchctl kickstart {} failed: {}", launchd::TARGET, says.trim())))
}
