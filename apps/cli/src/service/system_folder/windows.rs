//! Windows has no system folder, since installing a hub as a service isn't built there, so none of these is ever
//! called.

use std::path::{Path, PathBuf};

use protocol::StampedBuild;
use protocol::paths::DaemonFiles;

/// Windows keeps no mask. What's made in a folder takes the folder's access list.
pub(in crate::service) fn make_for_everyone() {}

pub(in crate::service) enum SystemFolder {}

pub(in crate::service) enum Staged {}

impl SystemFolder {
    pub(in crate::service) fn of_this_machine() -> Option<Self> {
        None
    }

    pub(in crate::service) fn stage(
        &self,
        _build: &StampedBuild,
        _daemon: &DaemonFiles,
        _cli: &Path,
    ) -> anyhow::Result<Staged> {
        match *self {}
    }

    pub(in crate::service) fn publish(&self, _staged: &Staged) -> anyhow::Result<&Path> {
        match *self {}
    }

    pub(in crate::service) fn launcher(&self, _shipped: &DaemonFiles) -> anyhow::Result<Option<PathBuf>> {
        match *self {}
    }

    pub(in crate::service) fn discard(&self, _staged: &Staged) {
        match *self {}
    }

    pub(in crate::service) fn remove(&self) -> anyhow::Result<bool> {
        match *self {}
    }
}

impl Staged {
    pub(in crate::service) fn cli(&self) -> PathBuf {
        match *self {}
    }
}
