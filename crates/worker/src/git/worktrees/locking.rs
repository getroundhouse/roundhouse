use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use process::Environment;
use protocol::client::ApiError;
use tracing::info;

use super::super::{GitOutput, git, git_error, git_ok, git_ok_bytes, nul_separated, off_thread, path_from_git};

/// Never deleted, since workers share it. Not named like git's own `.lock` files, which people are told they can
/// delete when one is left behind. *Unconfirmed*
const LOCK: &str = "roundhouse-worktrees";

pub(crate) const WAITING: &str = "waiting for git elsewhere to be done with the repository's worktrees";

/// Taken after any other lock a worker holds as it changes a worktree, such as `Deleting`'s, never before one. Never
/// asked for while it's held, since the second ask would wait on the first, even in one process.
pub(in crate::git) struct Worktrees {
    cwd: PathBuf,
    given: Environment,
    pub(super) lock: PathBuf,
}

pub(in crate::git) struct Changing {
    cwd: PathBuf,
    given: Environment,
    _file: File,
}

pub(in crate::git) struct Reading {
    cwd: PathBuf,
    given: Environment,
    _file: File,
}

#[derive(Clone, Copy)]
pub(in crate::git) enum Hold {
    /// For a command that changes the worktrees.
    Alone,
    /// For a command that only reads them.
    BesideOthersReading,
}

impl Worktrees {
    pub(in crate::git) async fn of(given: &Environment, cwd: &Path) -> Result<Self, ApiError> {
        let dir = git_ok(given, cwd, &["rev-parse", "--path-format=absolute", "--git-common-dir"]).await?;
        Ok(Self { cwd: cwd.to_path_buf(), given: given.clone(), lock: PathBuf::from(dir.trim()).join(LOCK) })
    }

    pub(in crate::git) async fn changing(&self) -> Result<Changing, ApiError> {
        Ok(Changing { cwd: self.cwd.clone(), given: self.given.clone(), _file: self.hold(Hold::Alone).await? })
    }

    pub(in crate::git) async fn reading(&self) -> Result<Reading, ApiError> {
        let file = self.hold(Hold::BesideOthersReading).await?;
        Ok(Reading { cwd: self.cwd.clone(), given: self.given.clone(), _file: file })
    }

    async fn hold(&self, how: Hold) -> Result<File, ApiError> {
        let failed =
            |e: io::Error| git_error(format!("couldn't lock the repository's worktrees, {}: {e}", self.lock.display()));
        held(&self.lock, how, WAITING).await.map_err(failed)
    }
}

/// Makes the lock's file if it isn't there, though not its directory.
pub(in crate::git) async fn held(path: &Path, how: Hold, waiting: &'static str) -> io::Result<File> {
    let file = off_thread(path.to_path_buf(), |path| open(&path)).await?;
    let tried = match how {
        Hold::Alone => file.try_lock(),
        Hold::BesideOthersReading => file.try_lock_shared(),
    };
    match tried {
        Ok(()) => return Ok(file),
        Err(TryLockError::WouldBlock) => {
            info!(
                name: "git.lock_waited_for",
                lock = %path.display(),
                waiting,
                "Waiting for a lock that's held elsewhere"
            );
        }
        Err(TryLockError::Error(e)) => return Err(e),
    }
    // Off the runtime's threads, since it blocks for as long as whatever holds it elsewhere takes.
    off_thread(path.to_path_buf(), move |_| {
        match how {
            Hold::Alone => file.lock(),
            Hold::BesideOthersReading => file.lock_shared(),
        }
        .map(|()| file)
    })
    .await
}

/// Opens the lock file at `path`, only to read if this user can't write it, as in a repository shared with someone
/// whose worker made it, since a lock needs only the file open.
fn open(path: &Path) -> io::Result<File> {
    match OpenOptions::new().create(true).truncate(false).write(true).open(path) {
        Err(refused) if refused.kind() == io::ErrorKind::PermissionDenied => File::open(path).map_err(|_| refused),
        opened => opened,
    }
}

impl Changing {
    /// A worktree deleted by hand still holds its path and branch. A repository-wide prune would also
    /// discard the indexes of worktrees on disconnected drives.
    pub(in crate::git) async fn forget_missing(&self, path: &Path) -> Result<(), ApiError> {
        let listed = list(&self.given, &self.cwd).await?;
        let stale = off_thread(path.to_owned(), move |path| {
            let Some(parent) = path.parent() else { return Ok(false) };
            for other in prunable(&listed).filter(|p| p.file_name() == path.file_name()) {
                // Only the parent can be resolved while the worktree is missing.
                let Some(dir) = other.parent().and_then(|p| p.canonicalize().ok()) else { continue };
                if dir == parent.canonicalize()? {
                    return match path.symlink_metadata() {
                        Ok(_) => Ok(false),
                        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
                        Err(e) => Err(e),
                    };
                }
            }
            Ok(false)
        })
        .await
        .map_err(|e| git_error(format!("checking for a missing worktree at {}: {e}", path.display())))?;
        if stale {
            self.remove(&["--", &path.to_string_lossy()]).await?;
        }
        Ok(())
    }

    pub(in crate::git) async fn add(&self, path: &Path, args: &[&str]) -> Result<GitOutput, ApiError> {
        self.forget_missing(path).await?;
        git(&self.given, &self.cwd, &[&["worktree", "add"], args].concat()).await
    }

    pub(in crate::git) async fn remove(&self, args: &[&str]) -> Result<(), ApiError> {
        git_ok(&self.given, &self.cwd, &[&["worktree", "remove"], args].concat()).await.map(drop)
    }
}

async fn list(given: &Environment, cwd: &Path) -> Result<Vec<u8>, ApiError> {
    git_ok_bytes(given, cwd, &["worktree", "list", "--porcelain", "-z"]).await
}

fn prunable(listed: &[u8]) -> impl Iterator<Item = PathBuf> {
    let mut path = None;
    nul_separated(listed).filter_map(move |field| {
        if let Some(name) = field.strip_prefix(b"worktree ") {
            path = Some(name);
        } else if field.starts_with(b"prunable ") {
            return path.take().map(path_from_git);
        }
        None
    })
}

impl Reading {
    /// Compare canonical paths because Git and the hub spell the same Windows path differently.
    pub(in crate::git) async fn lists(&self, folder: &Path) -> Result<bool, ApiError> {
        let listed = list(&self.given, &self.cwd).await?;
        off_thread(folder.to_owned(), move |folder| {
            let folder = folder.canonicalize()?;
            for path in nul_separated(&listed).filter_map(|line| line.strip_prefix(b"worktree ")) {
                match path_from_git(path).canonicalize() {
                    Ok(path) if path == folder => return Ok(true),
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(false)
        })
        .await
        .map_err(|e| git_error(format!("couldn't check linked worktrees: {e}")))
    }

    pub(in crate::git) async fn fetch(&self, args: &[&str]) -> Result<GitOutput, ApiError> {
        git(&self.given, &self.cwd, &[&["fetch"], args].concat()).await
    }
}
