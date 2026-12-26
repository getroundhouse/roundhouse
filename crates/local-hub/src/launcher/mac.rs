use std::io;
use std::path::Path;
use std::time::Duration;

use process::OsUser;
use protocol::paths::{DaemonFiles, Paths};

use super::asking::once_started;
use super::registering::register;
use crate::launchctl::{KickstartError, kickstart};

/// In the property list too, and what macOS has recorded against the launcher, so it can't change.
pub(super) const LABEL: &str = "dev.getroundhouse.hub-launcher";

/// Long enough for a busy Mac to start the launcher, and for its hub to take its lock.
const STARTING: Duration = Duration::from_secs(5);

/// Returns once a hub has its lock. Fails where launchd can't start this one, such as on a Mac whose user has turned
/// the launcher off, so the caller starts it directly.
pub(crate) fn start(paths: &Paths, copy: &DaemonFiles) -> io::Result<()> {
    let build = copy.whole().parent().and_then(Path::file_name);
    let build = build.ok_or_else(|| io::Error::other("the hub's copy is in no folder"))?;
    process::point_link(Path::new(build), &paths.launched_hub_copy())?;
    let user = OsUser::of_this_process()?.ok_or_else(|| io::Error::other("this user isn't on this Mac"))?;
    let job = format!("gui/{}/{LABEL}", user.uid);
    once_started(&paths.lock, STARTING, || match kickstart(&job, STARTING) {
        Err(KickstartError::NotLoaded(_)) => {
            register()?;
            kickstart(&job, STARTING).map_err(io::Error::other)
        }
        asked => asked.map_err(io::Error::other),
    })
}
