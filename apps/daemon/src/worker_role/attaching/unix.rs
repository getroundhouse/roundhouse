use std::path::Path;

use anyhow::Context;

use crate::worker_role::Given;

/// The socket is named relative to the state directory. It starts no worker, so with none there it fails, and the hub
/// ends whatever it finds on the instance.
pub(crate) fn attach(given: &Given) -> anyhow::Result<()> {
    let state_dir = &given.state_dir;
    std::env::set_current_dir(state_dir).with_context(|| format!("moving into {}", state_dir.display()))?;
    worker::attach(Path::new(protocol::paths::WORKER_SOCKET_FILE))?;
    Ok(())
}
