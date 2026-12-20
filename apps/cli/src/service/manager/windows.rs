use local_hub::service::Service;

use crate::service::installing::NOT_ON_WINDOWS;

pub(crate) fn define(_service: &Service) -> anyhow::Result<()> {
    anyhow::bail!(NOT_ON_WINDOWS)
}

pub(crate) fn start() -> anyhow::Result<()> {
    anyhow::bail!(NOT_ON_WINDOWS)
}

pub(crate) fn unregister() -> anyhow::Result<bool> {
    anyhow::bail!(NOT_ON_WINDOWS)
}
