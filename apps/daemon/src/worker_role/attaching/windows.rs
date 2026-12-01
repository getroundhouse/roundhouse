//! An earlier build's workers on Windows ran on their hub's pipes and stopped with it, so none is left for this to
//! reach, and the hub ends what it finds, as it ends any worker it can't reach.

use crate::worker_role::Given;

pub(crate) fn attach(_given: &Given) -> anyhow::Result<()> {
    Err(anyhow::anyhow!("a worker listens only where there are Unix sockets"))
}
