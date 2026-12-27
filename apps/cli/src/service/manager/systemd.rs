use std::path::Path;

use anyhow::Context;
use local_hub::service::Service;
use local_hub::service::systemd::{UNIT, UNIT_FILE, systemd_unit};

use super::command::run;
use super::system_file;

/// A client then reads the unit as the service running its data directory's hub, so it starts no hub in the
/// service's place.
pub(crate) fn define(service: &Service) -> anyhow::Result<()> {
    system_file::write(Path::new(UNIT_FILE), &systemd_unit(service))
}

/// Stops the agents of a hub that's already running, since systemd signals the hub, which then ends its workers.
pub(crate) fn start() -> anyhow::Result<()> {
    run("systemctl", &["daemon-reload"])?;
    run("systemctl", &["enable", UNIT])?;
    run("systemctl", &["restart", UNIT])
}

/// Says whether there was a service to remove.
pub(crate) fn unregister() -> anyhow::Result<bool> {
    if !Path::new(UNIT_FILE).exists() {
        return Ok(false);
    }
    run("systemctl", &["disable", "--now", UNIT])?;
    std::fs::remove_file(UNIT_FILE).with_context(|| format!("removing {UNIT_FILE}"))?;
    run("systemctl", &["daemon-reload"])?;
    Ok(true)
}
