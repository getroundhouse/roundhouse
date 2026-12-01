use local_hub::service::Service;

pub(crate) fn define(_service: &Service) -> anyhow::Result<()> {
    anyhow::bail!("installing a hub as a service isn't built on Windows yet")
}

pub(crate) fn start() -> anyhow::Result<()> {
    anyhow::bail!("installing a hub as a service isn't built on Windows yet")
}

pub(crate) fn unregister() -> anyhow::Result<()> {
    anyhow::bail!("installing a hub as a service isn't built on Windows yet")
}
