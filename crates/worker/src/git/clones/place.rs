use std::path::PathBuf;

use private_files::managed_clones::{name, project};
use protocol::model::ProjectId;
use protocol::worker::RepoSource;

/// Starts with a dot, which no clone's name does, so the clones directory lists only whole clones.
pub(super) const MAKING: &str = ".making";

pub(crate) struct Clones {
    pub(super) dir: PathBuf,
}

impl Clones {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The checkout, or where the clone of the address is, whether or not it's there.
    pub(crate) fn repository(&self, source: &RepoSource) -> PathBuf {
        match source {
            RepoSource::Checkout { path } => PathBuf::from(path),
            RepoSource::Clone { url } => self.of(url),
            RepoSource::ProjectClone { project_id, url } => self.project(project_id).of(url),
        }
    }

    /// A project can be renamed. Its ID stays the same and needn't be a valid path component.
    pub(super) fn project(&self, id: &ProjectId) -> Self {
        Self::new(self.dir.join(project(id.as_str())))
    }

    pub(super) fn of(&self, url: &str) -> PathBuf {
        self.dir.join(name(url))
    }

    /// The lock's file is never deleted, since workers share it.
    pub(super) fn making(&self, url: &str) -> (PathBuf, PathBuf) {
        let (making, name) = (self.dir.join(MAKING), name(url));
        (making.join(&name), making.join(format!("{name}.lock")))
    }
}
