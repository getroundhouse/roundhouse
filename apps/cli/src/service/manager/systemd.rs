//! systemd, which runs the hub as a system service: writing its unit, and enabling, starting and removing it with
//! `systemctl`.

use std::path::Path;

use anyhow::Context;
use local_hub::service::Service;
use local_hub::service::systemd::{UNIT, UNIT_FILE, systemd_unit};

use super::command::run;
use super::system_file;

/// Writes the unit, which a client then reads as the service running its data directory's hub, so it starts none of its
/// own in the service's place.
pub(crate) fn define(service: &Service) -> anyhow::Result<()> {
    system_file::write(Path::new(UNIT_FILE), &systemd_unit(service))
}

/// Starts the unit [`define`] wrote, restarting the one it replaces. The workers of the hub that stops keep running,
/// since the unit has systemd stop only the hub.
pub(crate) fn start() -> anyhow::Result<()> {
    run("systemctl", &["daemon-reload"])?;
    run("systemctl", &["enable", UNIT])?;
    run("systemctl", &["restart", UNIT])
}

/// Stops the service and removes it.
pub(crate) fn unregister() -> anyhow::Result<()> {
    anyhow::ensure!(Path::new(UNIT_FILE).exists(), "no hub is installed as a service here");
    run("systemctl", &["disable", "--now", UNIT])?;
    std::fs::remove_file(UNIT_FILE).with_context(|| format!("removing {UNIT_FILE}"))?;
    run("systemctl", &["daemon-reload"])
}
