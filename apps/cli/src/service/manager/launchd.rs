use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;
use local_hub::service::Service;
use local_hub::service::launchd::{PLIST, TARGET, launch_daemon};

use super::command::run;
use super::system_file;

const BOOTSTRAP_FOR: Duration = Duration::from_secs(10);
const BOOTSTRAP_EVERY: Duration = Duration::from_millis(500);

/// A client then reads the launch daemon as the service running its data directory's hub, so it starts none of its
/// own in the service's place.
pub(crate) fn define(service: &Service) -> anyhow::Result<()> {
    system_file::write(Path::new(PLIST), &launch_daemon(service))
}

/// The workers of the hub it stops keep running, since each runs in a session of its own, which launchd leaves alone,
/// as `docs/reference/launchd.md` says.
pub(crate) fn start() -> anyhow::Result<()> {
    if is_loaded()? {
        run("launchctl", &["bootout", TARGET])?;
    }
    // In case someone disabled it, which would keep it from starting at boot.
    run("launchctl", &["enable", TARGET])?;
    bootstrap()
}

/// launchd can refuse a bootstrap just after a bootout, and take the same one a moment later, as
/// `docs/reference/launchd.md` says.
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

/// Says whether there was a service to remove.
pub(crate) fn unregister() -> anyhow::Result<bool> {
    if !Path::new(PLIST).exists() {
        return Ok(false);
    }
    if is_loaded()? {
        run("launchctl", &["bootout", TARGET])?;
    }
    std::fs::remove_file(PLIST).with_context(|| format!("removing {PLIST}"))?;
    Ok(true)
}

fn is_loaded() -> anyhow::Result<bool> {
    let output = Command::new("launchctl").args(["print", TARGET]).output().context("running launchctl")?;
    Ok(output.status.success())
}
