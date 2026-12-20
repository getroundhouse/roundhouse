use super::super::{GitOutput, git, git_error, git_ok, off_thread};
use process::Environment;
use protocol::client::ApiError;
use std::collections::HashSet;
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use tracing::info;

/// The lock's file, in the repository's git directory. Never deleted, since workers share it. Not named as git names
/// its own short-lived `.lock` files, which people are told they can delete when one is left behind. *Unconfirmed*
const LOCK: &str = "roundhouse-worktrees";

/// What a worker logs when it has to wait for the lock, since that's why making or removing a worktree can take a
/// while.
pub(crate) const WAITING: &str = "waiting for git elsewhere to be done with the repository's worktrees";

/// A repository's worktrees, which a worker changes only while it holds their lock alone, with [`Worktrees::changing`],
/// and reads every one of only while it holds it beside others reading, with [`Worktrees::reading`]. What each holds
/// is the only way to run the commands it's for.
///
/// It's taken after any other lock a worker holds as it changes a worktree, such as `Deleting`'s, and never before
/// one. And it's never asked for while it's held, since the second ask would wait on the first, even in one process.
pub(in crate::git) struct Worktrees {
    /// Where git runs: the repository's own checkout, or one of its worktrees.
    cwd: PathBuf,
    /// What each git it runs is given.
    given: Environment,
    pub(super) lock: PathBuf,
}

/// A repository's worktrees, held alone.
pub(in crate::git) struct Changing {
    cwd: PathBuf,
    given: Environment,
    _file: File,
}

/// A repository's worktrees, held beside others reading them, so nothing changes them meanwhile.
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
    /// The worktrees of the repository that `cwd` is in, whether its own checkout or one of its worktrees.
    pub(in crate::git) async fn of(given: &Environment, cwd: &Path) -> Result<Self, ApiError> {
        let dir = git_ok(given, cwd, &["rev-parse", "--path-format=absolute", "--git-common-dir"]).await?;
        Ok(Self { cwd: cwd.to_path_buf(), given: given.clone(), lock: PathBuf::from(dir.trim()).join(LOCK) })
    }

    /// Waits until nothing else holds them.
    pub(in crate::git) async fn changing(&self) -> Result<Changing, ApiError> {
        Ok(Changing { cwd: self.cwd.clone(), given: self.given.clone(), _file: self.hold(Hold::Alone).await? })
    }

    /// Waits until nothing that changes them holds them.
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

/// The lock whose file is at `path`, held as `how` says, once nothing else holds it in a way that keeps it from this.
/// Its file is made if it isn't there, in a directory that is. Logs `waiting`, with the file, when it has to wait,
/// since that's why what it's for can take a while.
pub(in crate::git) async fn held(path: &Path, how: Hold, waiting: &'static str) -> io::Result<File> {
    let file = off_thread(path.to_path_buf(), |path| open(&path)).await?;
    let tried = match how {
        Hold::Alone => file.try_lock(),
        Hold::BesideOthersReading => file.try_lock_shared(),
    };
    match tried {
        Ok(()) => return Ok(file),
        Err(TryLockError::WouldBlock) => info!(lock = %path.display(), "{waiting}"),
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

/// Opens the lock's file, making it if it isn't there. Only to read, if this user can't write it, as in a repository
/// shared with someone whose worker made it, since holding the lock needs only the file open, on a local disk at
/// least. If that fails too, the refusal to write is what says why.
fn open(path: &Path) -> io::Result<File> {
    match OpenOptions::new().create(true).truncate(false).write(true).open(path) {
        Err(refused) if refused.kind() == io::ErrorKind::PermissionDenied => File::open(path).map_err(|_| refused),
        opened => opened,
    }
}

impl Changing {
    /// Has git forget the worktrees whose directories have gone, as by an agent's `rm -rf`, which stay registered and
    /// would refuse their paths and their branches.
    pub(in crate::git) async fn prune(&self) -> Result<(), ApiError> {
        git_ok(&self.given, &self.cwd, &["worktree", "prune"]).await.map(drop)
    }

    /// Existing linked worktree directories, skipping the checkout itself. Git and the hub spell paths
    /// differently on Windows, so compare canonical paths.
    pub(in crate::git) async fn linked_paths(&self) -> Result<HashSet<PathBuf>, ApiError> {
        let listed = git_ok(&self.given, &self.cwd, &["worktree", "list", "--porcelain", "-z"]).await?;
        off_thread(self.cwd.clone(), move |_| {
            let mut paths = HashSet::new();
            for path in listed.split('\0').filter_map(|line| line.strip_prefix("worktree ")).skip(1) {
                match Path::new(path).canonicalize() {
                    Ok(path) => {
                        paths.insert(path);
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(paths)
        })
        .await
        .map_err(|e| git_error(format!("couldn't check linked worktrees: {e}")))
    }

    pub(in crate::git) async fn repair(&self) -> Result<(), ApiError> {
        git_ok(&self.given, &self.cwd, &["worktree", "repair"]).await.map(drop)
    }

    /// Runs `git worktree add` with `args`.
    pub(in crate::git) async fn add(&self, args: &[&str]) -> Result<GitOutput, ApiError> {
        git(&self.given, &self.cwd, &[&["worktree", "add"], args].concat()).await
    }

    /// Runs `git worktree remove` with `args`.
    pub(in crate::git) async fn remove(&self, args: &[&str]) -> Result<(), ApiError> {
        git_ok(&self.given, &self.cwd, &[&["worktree", "remove"], args].concat()).await.map(drop)
    }
}

impl Reading {
    /// Runs `git fetch` with `args`.
    pub(in crate::git) async fn fetch(&self, args: &[&str]) -> Result<GitOutput, ApiError> {
        git(&self.given, &self.cwd, &[&["fetch"], args].concat()).await
    }
}
