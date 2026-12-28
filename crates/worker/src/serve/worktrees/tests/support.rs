use std::path::Path;
use std::sync::Arc;

use protocol::worker::{ArchiveScript, RemoveWorkspace, RepoSource};
use tokio::sync::watch;

use crate::git::tests::{new_repo, prepare, run};
use crate::serve::State;
pub(super) use crate::serve::tests::config;

/// A worker for the workspace `alder`, whose own worktree is made, in a repository with an ignored `.env` in its main
/// checkout.
pub(super) struct Served {
    _dir: tempfile::TempDir,
    pub(super) state: Arc<State>,
    pub(super) source: RepoSource,
    pub(super) own: String,
}

/// With no hub connected.
pub(super) fn state(config: crate::serve::Config) -> Arc<State> {
    Arc::new(State::new(config, watch::channel(None).1))
}

pub(super) async fn served() -> Served {
    let dir = tempfile::tempdir().unwrap();
    let repo = new_repo(dir.path());
    std::fs::write(repo.join(".gitignore"), "ignored/\n.env\n").unwrap();
    run(&repo, &["commit", "-qam", "ignore .env"]);
    std::fs::write(repo.join(".env"), "SECRET=1\n").unwrap();
    let state = state(config(dir.path()));
    let own = prepare(&dir.path().join("ws"), &repo, "alder", None).await.unwrap().path;
    Served { state, source: RepoSource::Checkout { path: repo.to_str().unwrap().to_string() }, own, _dir: dir }
}

impl Served {
    /// Makes another worktree for the workspace, on `alder/try`.
    pub(super) fn child(&self) -> String {
        let children = Path::new(&self.own).with_file_name(".children");
        let path = children.join("alder").join("try").to_str().unwrap().to_string();
        run(Path::new(&self.own), &["worktree", "add", "-q", "-b", "alder/try", &path]);
        path
    }

    pub(super) fn archiving(&self, script: Option<&str>) -> ArchiveScript {
        let script = script.map(str::to_owned);
        ArchiveScript { script, source: self.source.clone(), path: self.own.clone(), env: vec![] }
    }

    pub(super) fn removing(&self, path: &str, force: bool) -> RemoveWorkspace {
        let own = (path != self.own).then(|| self.own.clone());
        RemoveWorkspace { source: self.source.clone(), path: path.to_string(), force, own }
    }
}
