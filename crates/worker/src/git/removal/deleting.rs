use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use process::{Environment, RunningProgram};
use protocol::client::{ApiError, ErrorCode};
use protocol::worker::RemoveWorkspace;
use tracing::{error, info, warn};

use super::super::{Worktrees, git, git_error, git_ok, off_thread, status};
use super::forgotten::{forgotten, remove_forgotten};
use crate::deleting::Deleter;

/// Beside the worktrees, so moving one in is a rename on the same disk. No workspace's name starts with a dot.
pub(crate) const DELETING: &str = ".deleting";
/// In [`DELETING`], and never deleted, since workers that archive at once share it.
pub(crate) const LOCK: &str = ".lock";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Force {
    No,
    Yes,
    /// Past git's own lock on one it was stopped part way through making, which git removes only when told twice.
    PartMade,
}

/// Keeps the branch when Git is available. Returns when the path is free, before deferred deletion finishes.
pub async fn remove_workspace(
    given: &Environment,
    repo: &Path,
    asked: &RemoveWorkspace,
    deleter: &Deleter,
) -> Result<(), ApiError> {
    remove_workspace_with(given, repo, asked, deleter, || {}).await
}

pub(super) async fn remove_workspace_with(
    given: &Environment,
    repo: &Path,
    asked: &RemoveWorkspace,
    deleter: &Deleter,
    on_lock_blocked: impl FnOnce() + Send + 'static,
) -> Result<(), ApiError> {
    let worktree = Path::new(&asked.path);
    // Another of a workspace's worktrees waits to be deleted where the workspace's worktree would, beside the
    // workspaces, since every archive in the repository clears what waits there, and nothing clears a folder of
    // `.children/`.
    let beside = asked.own.as_deref().map_or(worktree, Path::new);
    let deleting = beside.with_file_name(DELETING);
    if asked.source.checkout().is_none()
        || !super::missing::remove_if_missing(given, repo, worktree, asked.force, &deleting, deleter).await?
    {
        remove(given, repo, worktree, asked.force, &deleting, deleter, on_lock_blocked).await?;
    }
    if asked.own.is_some()
        && let Some(folder) = worktree.parent()
    {
        // Its workspace's folder in `.children/`, if this was the last in it.
        let _ = off_thread(folder.to_path_buf(), std::fs::remove_dir).await;
    }
    Ok(())
}

async fn remove(
    given: &Environment,
    repo: &Path,
    worktree: &Path,
    force: bool,
    deleting: &Path,
    deleter: &Deleter,
    on_lock_blocked: impl FnOnce() + Send + 'static,
) -> Result<(), ApiError> {
    let path = &*worktree.to_string_lossy();
    if !off_thread(worktree.to_path_buf(), |worktree| Ok(worktree.exists())).await.unwrap_or(true) {
        // Under `Deleting`'s lock, so we can't forget one moved aside meanwhile.
        let held = match Deleting::lock(deleting).await {
            Ok(held) => Some(held),
            // The folder it was in has gone too, and with it anything waiting.
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                warn!(
                    name: "worktree.deleting_unlocked",
                    path = %deleting.display(),
                    error = %e,
                    "Couldn't lock where worktrees wait to be deleted, so they aren't deleted"
                );
                None
            }
        };
        Worktrees::of(given, repo).await?.changing().await?.forget_missing(worktree).await?;
        if let Some(held) = held {
            held.delete_waiting(given, deleter).await;
        }
        return Ok(());
    }
    let found = git(given, worktree, &["rev-parse", "--absolute-git-dir"]).await?;
    if !found.status.success() && forgotten(given, repo, worktree).await? {
        return remove_forgotten(given, worktree, force, deleting, deleter).await;
    }
    let record = PathBuf::from(found.succeeded()?.trim());
    if !force {
        if let Some(loss) = status(given, path).await?.loss_if_removed() {
            return Err(ApiError::new(ErrorCode::NeedsForce, loss));
        }
        // As git refuses them, since a submodule's own commits are in the worktree. Moving it aside skips git's check.
        if has_submodules(given, worktree, &record).await? {
            return Err(ApiError::new(ErrorCode::NeedsForce, "it has submodules, whose own commits would go with it"));
        }
    }
    let force = match force {
        false => Force::No,
        true if locked_part_made(&record).await => Force::PartMade,
        true => Force::Yes,
    };
    // `forget` takes the record being gone to mean git has forgotten the worktree, so it has to be there to begin with.
    if !off_thread(record.clone(), |record| Ok(record.is_dir())).await.unwrap_or(false) {
        return Err(git_error(format!("git's record of {path} isn't at {}, where git said it is", record.display())));
    }
    let held = Deleting::lock_with(deleting, on_lock_blocked).await.map_err(|e| couldnt_lock(deleting, &e))?;
    let moved = held.move_in(worktree).await?;
    forget(given, repo, worktree, force, &record, &moved).await?;
    held.delete_waiting(given, deleter).await;
    Ok(())
}

pub(super) fn couldnt_lock(deleting: &Path, e: &io::Error) -> ApiError {
    git_error(format!("couldn't lock {} to move the worktree there: {e}", deleting.display()))
}

async fn remove_in_place(given: &Environment, repo: &Path, path: &str, force: Force) -> Result<(), ApiError> {
    let mut args = match force {
        Force::No => vec![],
        Force::Yes => vec!["--force"],
        Force::PartMade => vec!["--force", "--force"],
    };
    args.push(path);
    Worktrees::of(given, repo).await?.changing().await?.remove(&args).await
}

/// Removes the worktree if a `git worktree add` was stopped part way through making it, which nothing finishes, and
/// says whether it was. The directory is deleted after git forgets it, since git's checkout can still be writing there
/// a moment after git is stopped.
pub(in super::super) async fn remove_part_made(
    given: &Environment,
    repo: &Path,
    worktree: &Path,
) -> Result<bool, ApiError> {
    if !worktree.join(".git").exists() {
        return Ok(false);
    }
    let found = git(given, worktree, &["rev-parse", "--absolute-git-dir"]).await?;
    let record = PathBuf::from(found.stdout.trim());
    if !found.status.success() || !locked_part_made(&record).await {
        return Ok(false);
    }
    if let Err(refused) = remove_in_place(given, repo, &worktree.to_string_lossy(), Force::PartMade).await
        && off_thread(record, |record| Ok(record.exists())).await.unwrap_or(true)
    {
        return Err(refused);
    }
    match off_thread(worktree.to_path_buf(), std::fs::remove_dir_all).await {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            Err(git_error(format!("deleting what was left of {}: {e}", worktree.display())))
        }
        _ => Ok(true),
    }
}

/// Git locks a worktree with `initializing` while it makes it, and leaves that only when stopped part way.
pub(in super::super) async fn locked_part_made(record: &Path) -> bool {
    let reason = off_thread(record.join("locked"), std::fs::read_to_string).await;
    reason.is_ok_and(|reason| reason.trim() == "initializing")
}

async fn has_submodules(given: &Environment, worktree: &Path, record: &Path) -> Result<bool, ApiError> {
    if off_thread(record.join("modules"), |modules| Ok(modules.is_dir())).await.unwrap_or(true) {
        return Ok(true);
    }
    let index = git_ok(given, worktree, &["ls-files", "--stage", "-z"]).await?;
    // Each entry is its mode, its object, its stage, a tab, and its path.
    let gitlinks: Vec<String> = index
        .split('\0')
        .filter(|entry| entry.starts_with("160000 "))
        .filter_map(|entry| entry.split_once('\t'))
        .map(|(_, path)| path.to_string())
        .collect();
    let checked_out =
        move |worktree: PathBuf| Ok(gitlinks.iter().any(|path| worktree.join(path).join(".git").exists()));
    // One that can't be read is taken to have them, so archiving asks rather than losing their commits.
    Ok(off_thread(worktree.to_path_buf(), checked_out).await.unwrap_or(true))
}

/// If git refuses, as for a locked worktree, it goes back, so a refusal changes nothing. Git may have forgotten it
/// already, as `git worktree prune` and `git gc` do a worktree whose directory is missing.
pub(super) async fn forget(
    given: &Environment,
    repo: &Path,
    worktree: &Path,
    force: Force,
    record: &Path,
    moved: &Path,
) -> Result<(), ApiError> {
    let path = worktree.to_string_lossy();
    let Err(refused) = remove_in_place(given, repo, &path, force).await else { return Ok(()) };
    if !off_thread(record.to_path_buf(), |record| Ok(record.exists())).await.unwrap_or(true) {
        return Ok(());
    }
    let Err(e) = rename(moved, worktree).await else { return Err(refused) };
    // Something made the path again meanwhile. Kept beside it, where nothing deletes it.
    let kept = worktree.with_file_name(format!(".{}-kept-{}", file_name(worktree), stamp()));
    match rename(moved, &kept).await {
        Ok(()) => Err(git_error(format!(
            "{}, and it couldn't go back to {path} ({e}), so it's in {}",
            refused.message,
            kept.display()
        ))),
        Err(also) => {
            error!(
                name: "worktree.not_put_back",
                path = %moved.display(),
                error = %e,
                also = %also,
                "A worktree git refused to remove couldn't be put back or kept"
            );
            Err(git_error(format!("{}, and it couldn't go back to {path} ({e})", refused.message)))
        }
    }
}

/// Locked from moving a worktree in until git has forgotten it or it has gone back, and while listing what's there,
/// so no worker deletes a worktree that may yet go back.
pub(super) struct Deleting {
    pub(super) dir: PathBuf,
    pub(super) _lock: File,
}

impl Deleting {
    /// Makes the directory if it isn't there, but not the one it's in.
    pub(super) async fn lock(dir: &Path) -> io::Result<Self> {
        Self::lock_with(dir, || {}).await
    }

    async fn lock_with(dir: &Path, on_blocked: impl FnOnce() + Send + 'static) -> io::Result<Self> {
        let lock = off_thread(dir.to_path_buf(), move |dir| {
            match std::fs::create_dir(&dir) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            }
            let file = OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(LOCK))?;
            match file.try_lock() {
                Ok(()) => Ok(file),
                Err(TryLockError::WouldBlock) => {
                    on_blocked();
                    file.lock().map(|()| file)
                }
                Err(TryLockError::Error(e)) => Err(e),
            }
        })
        .await?;
        Ok(Self { dir: dir.to_path_buf(), _lock: lock })
    }

    /// Fails if the worktree is on another disk or, on Windows, a process holds a file in it, and then leaves it as
    /// it was, since deleting it in place could stop part way.
    pub(super) async fn move_in(&self, worktree: &Path) -> Result<PathBuf, ApiError> {
        let moved = self.dir.join(format!("{}-{}", file_name(worktree), stamp()));
        let Err(e) = rename(worktree, &moved).await else { return Ok(moved) };
        let running = off_thread(worktree.to_path_buf(), |worktree| Ok(process::running_in(&worktree))).await;
        Err(git_error(format!(
            "couldn't move {} aside to delete it, so it's left as it was: {e}{}",
            worktree.display(),
            stop_first(&running.unwrap_or_default())
        )))
    }

    pub(super) async fn delete_waiting(self, given: &Environment, deleter: &Deleter) {
        let listed = off_thread(self.dir.clone(), |dir| {
            let mut waiting = Vec::new();
            for entry in std::fs::read_dir(dir)? {
                let entry = entry?;
                if entry.file_name() != LOCK {
                    waiting.push(entry.path());
                }
            }
            Ok(waiting)
        })
        .await;
        drop(self);
        match listed {
            Ok(waiting) if waiting.is_empty() => {}
            Ok(waiting) => {
                info!(name: "worktree.deleting", count = waiting.len(), "Deleting worktrees moved aside");
                deleter.start(given, &waiting);
            }
            Err(e) => {
                warn!(
                    name: "worktree.waiting_unlisted",
                    error = %e,
                    "Couldn't list the worktrees moved aside to delete them"
                );
            }
        }
    }
}

fn stop_first(running: &[RunningProgram]) -> String {
    if running.is_empty() {
        return String::new();
    }
    let each: Vec<String> = running
        .iter()
        .map(|it| format!("{} (PID {})", it.program.file_name().unwrap_or(it.program.as_os_str()).display(), it.pid))
        .collect();
    format!(". Running from it, so perhaps holding it: {}. Stop them, and archive again", each.join(", "))
}

fn stamp() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos())
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_default(|name| name.to_string_lossy().into_owned())
}

async fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let to = to.to_path_buf();
    off_thread(from.to_path_buf(), move |from| std::fs::rename(from, to)).await
}
