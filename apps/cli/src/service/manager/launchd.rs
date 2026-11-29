//! launchd, which runs the hub as a launch daemon: writing it, and loading and unloading it with `launchctl`.

use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;
use local_hub::service::Service;
use local_hub::service::launchd::{PLIST, TARGET, launch_daemon};

use super::command::run;
use super::system_file;

/// How long `bootstrap` keeps trying, and how long it waits between tries.
const BOOTSTRAP_FOR: Duration = Duration::from_secs(10);
const BOOTSTRAP_EVERY: Duration = Duration::from_millis(500);

/// Writes the launch daemon, which a client then reads as the service running its data directory's hub, so it starts
/// none of its own in the service's place.
pub(crate) fn define(service: &Service) -> anyhow::Result<()> {
    system_file::write(Path::new(PLIST), &launch_daemon(service))
}

/// Starts the launch daemon [`define`] wrote, stopping the one it replaces first. The workers of the hub it stops keep
/// running, since each runs in a session of its own, which launchd leaves alone, as `docs/reference/launchd.md` says.
pub(crate) fn start() -> anyhow::Result<()> {
    if is_loaded()? {
        run("launchctl", &["bootout", TARGET])?;
    }
    // In case someone disabled it, which would keep it from starting at boot.
    run("launchctl", &["enable", TARGET])?;
    bootstrap()
}

/// Loads the launch daemon, which starts it. launchd can refuse a bootstrap just after a bootout, with only
/// "Input/output error", and take the same one a moment later, as `docs/reference/launchd.md` says. So this tries
/// again for a few seconds, and then fails with launchctl's last error.
#[expect(clippy::disallowed_methods, reason = "the pace of trying again while launchd refuses the bootstrap")]
fn bootstrap() -> anyhow::Result<()> {
    let until = Instant::now() + BOOTSTRAP_FOR;
    loop {
        match run("launchctl", &["bootstrap", "system", PLIST]) {
            Err(_) if Instant::now() < until => thread::sleep(BOOTSTRAP_EVERY),
            done => return done,
        }
    }
}

/// Stops the launch daemon and removes it.
pub(crate) fn unregister() -> anyhow::Result<()> {
    anyhow::ensure!(Path::new(PLIST).exists(), "no hub is installed as a service here");
    if is_loaded()? {
        run("launchctl", &["bootout", TARGET])?;
    }
    std::fs::remove_file(PLIST).with_context(|| format!("removing {PLIST}"))
}

/// Whether launchd has the launch daemon loaded, which `launchctl print` answers only for one it has.
fn is_loaded() -> anyhow::Result<bool> {
    let output = Command::new("launchctl").args(["print", TARGET]).output().context("running launchctl")?;
    Ok(output.status.success())
}
