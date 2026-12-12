use serde::{Deserialize, Serialize};

use crate::checksum::Sha256;
use crate::model::WorkerTarget;

/// The hub's own build of the worker, for each kind of machine it has one for. A target is in `files` when the hub
/// holds its worker as a file, and in `published` when the hub's release published one.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkerBuilds {
    #[serde(rename = "workers")]
    pub files: Vec<WorkerBinary>,
    /// None from a hub from before hubs sent any.
    #[serde(rename = "published_workers", default, skip_serializing_if = "Vec::is_empty")]
    pub published: Vec<PublishedWorker>,
}

impl WorkerBuilds {
    /// A file before a published one, since a hub holds a file only where someone gave it that one to use.
    pub fn for_target(&self, target: &str) -> Option<WorkerBuild<'_>> {
        let file = self.files.iter().find(|worker| worker.target.as_str() == target).map(WorkerBuild::File);
        file.or_else(|| {
            self.published.iter().find(|worker| worker.target.as_str() == target).map(WorkerBuild::Published)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerBuild<'a> {
    File(&'a WorkerBinary),
    Published(&'a PublishedWorker),
}

/// A worker that's a file on the hub's machine, for a provider that can write a file into its instances.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WorkerBinary {
    pub target: WorkerTarget,
    pub path: String,
    /// Of the file, in hex, so the provider can tell whether an instance already holds it.
    pub sha256: String,
}

/// A worker inside the archive of the hub that the hub's release published for `target`. An instance fetches the
/// archive itself, so its provider needs no way to write a file into it, and the hub needs no copy. For Linux, the
/// archive is a gzipped tar with the worker, `roundhoused`, at its top.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PublishedWorker {
    pub target: WorkerTarget,
    /// Of the archive, whole, so a provider works out no part of it.
    pub url: String,
    /// Of the archive, not of the worker in it. An instance checks what it fetched against this before anything reads
    /// that, and a provider tells whether an instance already holds the worker by asking the worker its build.
    pub sha256: Sha256,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(target: &str) -> WorkerBinary {
        WorkerBinary { target: target.into(), path: format!("/workers/{target}"), sha256: "ab12".into() }
    }

    fn published(target: &str) -> PublishedWorker {
        PublishedWorker {
            target: target.into(),
            url: format!("https://releases.example/{target}.tar.gz"),
            sha256: Sha256::from([7; 32]),
        }
    }

    #[test]
    fn a_target_gets_its_file_before_its_published_worker_and_no_other_targets() {
        let builds = WorkerBuilds {
            files: vec![file("x86_64-unknown-linux-gnu")],
            published: vec![published("x86_64-unknown-linux-gnu"), published("aarch64-unknown-linux-gnu")],
        };

        assert_eq!(builds.for_target("x86_64-unknown-linux-gnu"), Some(WorkerBuild::File(&builds.files[0])));
        assert_eq!(builds.for_target("aarch64-unknown-linux-gnu"), Some(WorkerBuild::Published(&builds.published[1])));
        assert_eq!(builds.for_target("aarch64-apple-darwin"), None);
    }
}
