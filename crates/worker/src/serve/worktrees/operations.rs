use std::collections::HashMap;
use std::path::{Path, PathBuf};

use protocol::client::ApiError;
use protocol::worker::{
    AddChildWorktree, CaptureArchive, ChildWorktreeAdded, NamesGitHas, NamesGitHasReply, PrepareWorkspace,
    RemoveWorkspace, RestoreWorkspace, WatchChanges, WorktreeThere, WorktreeThereReply,
};
use tokio::sync::oneshot;
use tokio::task::{AbortHandle, JoinHandle};

use super::super::State;
use crate::branch_watch::Whose;
use crate::{branch_watch, changes_watch, git, setup};

#[derive(Default)]
pub(in super::super) struct Watches {
    pub(super) own: Option<AbortHandle>,
    pub(super) children: HashMap<PathBuf, AbortHandle>,
    pub(super) changes: HashMap<PathBuf, JoinHandle<()>>,
}

/// Lets go of the OS's watch only once `ended` has been waited for.
pub(in super::super) struct Stopped(JoinHandle<()>);

impl Stopped {
    fn stopping(watch: JoinHandle<()>) -> Self {
        watch.abort();
        Self(watch)
    }

    pub(super) async fn ended(self) {
        // Its stopping is the error, and a panic in it has ended it too.
        let _ = self.0.await;
    }
}

impl Watches {
    pub(super) fn start(&mut self, path: PathBuf, whose: Whose, watch: AbortHandle) {
        let earlier = match whose {
            Whose::Own => self.own.replace(watch),
            Whose::Child => self.children.insert(path, watch),
        };
        if let Some(earlier) = earlier {
            earlier.abort();
        }
    }

    pub(super) fn stop(&mut self, path: &Path) {
        if let Some(watching) = self.children.remove(path) {
            watching.abort();
        }
    }

    pub(super) fn watch_changes(&mut self, path: PathBuf, watch: JoinHandle<()>) -> Option<Stopped> {
        self.changes.insert(path, watch).map(Stopped::stopping)
    }

    pub(super) fn stop_changes(&mut self, path: &Path) -> Option<Stopped> {
        self.changes.remove(path).map(Stopped::stopping)
    }

    /// Stops every watch of changes, since each is for the hub that asked, and the next says again what it wants.
    pub(in super::super) fn stop_all_changes(&mut self) -> Vec<Stopped> {
        self.changes.drain().map(|(_, watching)| Stopped::stopping(watching)).collect()
    }

    /// Aborts every watch, so they stop now rather than once whatever they're reading is done.
    pub(in super::super) fn stop_all(&mut self) {
        self.stop_all_changes();
        let children = self.children.drain().map(|(_, watching)| watching);
        self.own.take().into_iter().chain(children).for_each(|w| w.abort());
    }
}

/// Makes the repository's clone first, if it's one, since a workspace is about to be made.
pub(in super::super) async fn names_git_has(state: &State, asked: NamesGitHas) -> Result<NamesGitHasReply, ApiError> {
    let (root, given) = (&state.config.workspaces_root, state.git_environment.current());
    let repo = state.clones.made_for(&given, &asked.source).await?;
    let names = git::names_git_has(&given, root, &asked.repo_name, asked.folder, &repo).await?;
    Ok(NamesGitHasReply { names })
}

pub(in super::super) async fn prepare(
    state: &State,
    asked: PrepareWorkspace,
) -> Result<protocol::worker::WorkspaceReady, ApiError> {
    let PrepareWorkspace { repo_name, source, workspace_name, branch, base_ref, folder } = asked;
    let (root, given) = (&state.config.workspaces_root, state.git_environment.current());
    let repo = state.clones.made_for(&given, &source).await?;
    let place = git::Place { root, repo_name: &repo_name, workspace_name: &workspace_name, folder };
    let ready = git::prepare_workspace(&given, place, &repo, &branch, base_ref.as_deref());
    ready.await
}

pub(in super::super) async fn capture_archive(
    state: &State,
    asked: CaptureArchive,
) -> Result<protocol::worker::ArchivedGit, ApiError> {
    let given = state.git_environment.current();
    let repo = state.clones.repository(&asked.source);
    let archived = git::capture_archived(&given, &repo, asked.force).await?;
    Ok(archived)
}

/// When `archived` is given, for an ephemeral workspace whose clone was destroyed on archive, makes the clone and
/// imports the saved bundle and branch refs into it first.
pub(in super::super) async fn restore(state: &State, asked: RestoreWorkspace) -> Result<(), ApiError> {
    let _alone = state.moves.alone(Path::new(&asked.path)).await;
    let given = state.git_environment.current();
    let repo = match &asked.archived {
        Some(archived) => {
            let repo = state.clones.made_for(&given, &asked.source).await?;
            git::restore_archived(&given, &repo, archived, &asked.branch).await?;
            repo
        }
        None => state.clones.repository(&asked.source),
    };
    // A worker can stop after moving the worktree aside, before retiring its temporary folder.
    if tokio::fs::symlink_metadata(&asked.path).await.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        state.retire_temporary(Path::new(&asked.path)).await?;
    }
    git::restore_workspace(&given, &repo, &asked.path, &asked.branch).await?;
    Ok(())
}

/// Stops watching its branches only once it's removed, so a refused removal leaves them watched.
pub(in super::super) async fn remove(state: &State, asked: RemoveWorkspace) -> Result<(), ApiError> {
    let path = Path::new(&asked.path);
    let _alone = state.moves.alone(path).await;
    // First, and waited for, since on Windows a watch's open handle on a folder can keep it from being removed, as
    // `docs/reference/file-watching.md` says.
    let watching = state.watches.lock().stop_changes(path);
    if let Some(stopped) = watching {
        stopped.ended().await;
    }
    // A terminal's working directory prevents Windows moving the worktree aside. A child
    // worktree can be removed without closing the workspace's terminals.
    let _terminals =
        if cfg!(windows) && asked.own.is_none() { Some(state.terminals.pause_for_removal().await) } else { None };
    let repo = state.clones.repository(&asked.source);
    git::remove_workspace(&state.git_environment.current(), &repo, &asked, &state.config.deleter).await?;
    if asked.own.is_none() {
        let _ = state.retire_temporary(path).await;
    }
    state.watches.lock().stop(path);
    state.changes.forget(path);
    Ok(())
}

pub(in super::super) async fn there(state: &State, asked: WorktreeThere) -> Result<WorktreeThereReply, ApiError> {
    let _alone = state.moves.alone(Path::new(&asked.path)).await;
    let there = git::worktree_there(&state.git_environment.current(), &asked.path).await?;
    if !there {
        let _ = state.retire_temporary(Path::new(&asked.path)).await;
    }
    Ok(WorktreeThereReply { there })
}

/// One made there before, as when a new hub asks again, is answered with, and gets what it's missing.
pub(in super::super) async fn add_child(
    state: &State,
    asked: AddChildWorktree,
) -> Result<ChildWorktreeAdded, ApiError> {
    let (checkout, path) = (asked.source.checkout().map(Path::new), Path::new(&asked.path));
    let _alone = state.moves.alone(path).await;
    let mut warnings = Vec::new();
    let given = state.git_environment.current();
    let commit = git::add_child_worktree(&given, Path::new(&asked.own), path, &asked.on, &mut warnings).await?;
    // Copying skips what's there, so one made before keeps what's changed in it since.
    let settings = setup::load_settings(checkout, path, state.config.home.as_deref(), &mut warnings);
    let copied = setup::copy_local_files(&given, checkout, path, &settings, &mut warnings).await;
    let branches = git::branches::read_now(&given, path).await.ok();
    Ok(ChildWorktreeAdded { commit, copied, warnings, branches })
}

/// A watch before is stopped and waited for first, so the two don't hold the OS's watches at once. Answers before the
/// OS's watch starts, so the summary comes after the reply.
pub(in super::super) async fn watch_changes(state: &State, asked: WatchChanges) -> Result<(), ApiError> {
    let WatchChanges { path, base_ref, watching, report_failures } = asked;
    let worktree = PathBuf::from(path);
    let earlier = state.watches.lock().stop_changes(&worktree);
    if let Some(earlier) = earlier {
        earlier.ended().await;
    }
    let Some(hub) = state.outbox.connection().await.filter(|_| watching) else { return Ok(()) };
    let (given, outbox, stopping) = (state.git_environment.changes(), state.outbox.clone(), state.stopping.subscribe());
    let watched = changes_watch::Watched { worktree: worktree.clone(), base_ref, report_failures };
    let watch = changes_watch::watch(given, state.changes.clone(), watched, outbox, hub, stopping);
    // One asked for at the same time, which this replaces in turn.
    let raced = state.watches.lock().watch_changes(worktree, tokio::spawn(watch));
    if let Some(raced) = raced {
        raced.ended().await;
    }
    Ok(())
}

/// Answers once the first frame of them is queued ahead of this reply, or the watch found it can't read them.
pub(in super::super) async fn watch_branches(state: &State, path: String, whose: Whose) -> Result<(), ApiError> {
    let (first, sent) = oneshot::channel();
    let path = PathBuf::from(path);
    let (given, outbox, stopping) = (state.git_environment.changes(), state.outbox.clone(), state.stopping.subscribe());
    let watching = branch_watch::watch(given, path.clone(), whose, outbox, stopping, first);
    state.watches.lock().start(path, whose, tokio::spawn(watching).abort_handle());
    let _ = sent.await;
    Ok(())
}
