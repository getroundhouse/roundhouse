//! Windows, which runs no hub as a service yet.

use local_hub::service::Service;

/// Refused, since a Windows service isn't built.
pub(crate) fn define(_service: &Service) -> anyhow::Result<()> {
    anyhow::bail!("installing a hub as a service isn't built on Windows yet")
}

/// Refused, since a Windows service isn't built, and never reached, since [`define`] refuses first.
pub(crate) fn start() -> anyhow::Result<()> {
    anyhow::bail!("installing a hub as a service isn't built on Windows yet")
}

/// Refused, since a Windows service isn't built.
pub(crate) fn unregister() -> anyhow::Result<()> {
    anyhow::bail!("installing a hub as a service isn't built on Windows yet")
}
