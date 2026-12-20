#[cfg(unix)]
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink as link};
#[cfg(windows)]
use std::os::windows::fs::symlink_dir as link;
use std::path::{Path, PathBuf};
use std::{fs, io};

use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::FilePath;
use serde::{Deserialize, Serialize};
use tracing::warn;
use uuid::Uuid;

use super::{Config, State};
use crate::context_dir::Folder;
use crate::{git, replacing};

const PREFIX: &str = "rh-";
const RANDOM_BYTES: usize = 16;
const LINK: &str = ".context/tmp";
const VARIABLES: &[&str] = if cfg!(windows) { &["TMPDIR", "TMP", "TEMP"] } else { &["TMPDIR"] };

/// A daemon can outlive the worktree. Give it the real path, so writing again can't recreate the worktree or put
/// anything in a restored workspace. Only the worker's record says where the folder is, even after a restart.
#[derive(Serialize, Deserialize)]
struct Temporary {
    worktree: PathBuf,
    directory: PathBuf,
    identity: Identity,
    generation: u128,
}

struct Record {
    file: PathBuf,
    scratch: PathBuf,
    worktree: PathBuf,
}

impl Record {
    fn new(config: &Config, worktree: &Path) -> Self {
        Self {
            file: config.state_dir.join("temporary.json"),
            scratch: config.scratch_dir.clone(),
            worktree: worktree.to_path_buf(),
        }
    }

    fn read(&self) -> io::Result<Option<Temporary>> {
        let bytes = match fs::read(&self.file) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            result => result?,
        };
        let saved: Temporary = serde_json::from_slice(&bytes)?;
        Ok((saved.worktree == self.worktree).then_some(saved))
    }

    fn provision(&self) -> io::Result<Temporary> {
        let worktree = self.worktree.canonicalize()?;
        if !worktree.is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no worktree folder"));
        }
        // The worker can itself inherit a relative TMPDIR or a link into the worktree. Resolve it once so
        // children with a different working directory and workers after a restart agree about the path.
        let old = match self.read()? {
            Some(saved) if saved.present()? && !saved.directory.canonicalize()?.starts_with(&worktree) => {
                return Ok(saved);
            }
            other => other,
        };
        let scratch = self.scratch.canonicalize().map_err(|e| {
            io::Error::other(format!("couldn't find the machine's temporary folder {}: {e}", self.scratch.display()))
        })?;
        if scratch.starts_with(&worktree) {
            return Err(io::Error::other(
                "the machine's temporary folder is inside the worktree. Set it outside the worktree and restart the worker",
            ));
        }
        let mut builder = tempfile::Builder::new();
        builder.prefix(PREFIX).rand_bytes(RANDOM_BYTES);
        let made = private_folder(&mut builder, &scratch)?;
        let saved = Temporary {
            worktree: self.worktree.clone(),
            directory: made.path().to_path_buf(),
            identity: identity(&made.path().metadata()?),
            generation: Uuid::new_v4().as_u128(),
        };
        fs::File::create_new(saved.marker())?;
        replacing::replace(&self.file, &serde_json::to_vec(&saved)?, None)?;
        let _ = made.keep();
        if let Some(old) = old.filter(Temporary::linked) {
            old.unlink();
        }
        Ok(saved)
    }

    /// Retire the record first, so a worker interrupted before either rename can finish the job. The next
    /// archive or restore retries any directory that the detached deleter couldn't remove.
    fn retire(&self) -> io::Result<Vec<PathBuf>> {
        let waiting = self.file.with_file_name("retired-temporary");
        if let Some(saved) = self.read()? {
            fs::create_dir_all(&waiting)?;
            fs::rename(&self.file, waiting.join(saved.generation.to_string()))?;
        }
        // A problem retrying earlier deletions can't prevent a restore once the active record is retired.
        Ok(self.waiting(&waiting).unwrap_or_else(|e| {
            warn!(name: "worktree.tmp_unlisted", error = %e, "Couldn't list retired temporary folders");
            Vec::new()
        }))
    }

    fn waiting(&self, waiting: &Path) -> io::Result<Vec<PathBuf>> {
        let entries = match fs::read_dir(waiting) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            result => result?,
        };
        let mut delete = Vec::new();
        for entry in entries {
            let entry = entry?;
            let Some(id) = entry.file_name().to_str().and_then(|name| name.parse::<u128>().ok()) else { continue };
            if !entry.file_type()?.is_file() {
                continue;
            }
            let file = entry.path();
            let saved: Temporary = serde_json::from_slice(&fs::read(&file)?)?;
            if saved.generation != id || saved.worktree != self.worktree {
                continue;
            }
            match saved.move_aside() {
                Ok(Some(path)) => delete.push(path),
                Ok(None) => fs::remove_file(file)?,
                Err(e) => warn!(name: "worktree.tmp_busy", error = %e,
                    "Couldn't move a retired temporary folder aside for deletion"),
            }
        }
        Ok(delete)
    }
}

#[cfg(unix)]
fn private_folder(builder: &mut tempfile::Builder<'_, '_>, root: &Path) -> io::Result<tempfile::TempDir> {
    builder.permissions(fs::Permissions::from_mode(0o700)).tempdir_in(root)
}

/// A directory on Windows inherits the permissions of the user's temporary folder.
#[cfg(windows)]
fn private_folder(builder: &mut tempfile::Builder<'_, '_>, root: &Path) -> io::Result<tempfile::TempDir> {
    builder.tempdir_in(root)
}

// If another directory has taken the old one's name, leave it alone.
#[cfg(windows)]
type Identity = u64;
#[cfg(unix)]
type Identity = (u64, u64);

#[cfg(windows)]
fn identity(metadata: &fs::Metadata) -> Identity {
    use std::os::windows::fs::MetadataExt as _;
    metadata.creation_time()
}

#[cfg(unix)]
fn identity(metadata: &fs::Metadata) -> Identity {
    (metadata.dev(), metadata.ino())
}

impl Temporary {
    // File IDs and creation times can be reused after a system cleanup. An empty file with a random name
    // gives this generation an independent check, even on another volume than the worker's state.
    fn marker(&self) -> PathBuf {
        self.directory.join(format!(".roundhouse-{}", self.generation))
    }

    fn present(&self) -> io::Result<bool> {
        let check = || -> io::Result<bool> {
            let found = fs::symlink_metadata(&self.directory)?;
            Ok(found.is_dir() && identity(&found) == self.identity && fs::symlink_metadata(self.marker())?.is_file())
        };
        match check() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            result => result,
        }
    }

    /// Only rename on the temporary filesystem. A process still using the old name can never write into a
    /// restored workspace, and the deleter never sees the name that process was given.
    fn move_aside(mut self) -> io::Result<Option<PathBuf>> {
        let aside = self.directory.with_file_name(format!("rh-deleting-{}", self.generation));
        if self.present()? {
            match fs::symlink_metadata(&aside) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => fs::rename(&self.directory, &aside)?,
                Err(e) => return Err(e),
                Ok(_) => return Err(io::Error::from(io::ErrorKind::AlreadyExists)),
            }
        }
        self.directory = aside;
        Ok(self.present()?.then_some(self.directory))
    }

    fn linked(&self) -> bool {
        fs::symlink_metadata(self.worktree.join(Folder::Context.path())).is_ok_and(|meta| meta.is_dir())
            && fs::read_link(self.worktree.join(LINK)).is_ok_and(|target| target == self.directory)
    }

    #[cfg(unix)]
    fn unlink(&self) {
        let _ = fs::remove_file(self.worktree.join(LINK));
    }

    #[cfg(windows)]
    fn unlink(&self) {
        let _ = fs::remove_dir(self.worktree.join(LINK));
    }

    /// Leave a name the project already uses alone. A link git would show as a change could block an archive.
    async fn offer_link(&self, given: &Environment) -> io::Result<()> {
        let at = self.worktree.clone();
        tokio::task::spawn_blocking(move || Folder::Context.make(&at)).await.map_err(io::Error::other)??;
        let path = self.worktree.join(LINK);
        if tokio::fs::symlink_metadata(&path).await.is_ok() {
            return Ok(());
        }
        // Where git doesn't say in time, none is made, so the link never holds up a launch or a shutdown.
        if git::ignored::is_ignored(given, &self.worktree, LINK).await.unwrap_or(false) {
            let target = self.directory.clone();
            tokio::task::spawn_blocking(move || link(target, path)).await.map_err(io::Error::other)??;
        }
        Ok(())
    }
}

impl State {
    pub(super) async fn workspace_environment(
        &self,
        worktree: &Path,
        given: &Environment,
    ) -> Result<Environment, ApiError> {
        let _alone = self.moves.alone(worktree).await;
        let record = Record::new(&self.config, worktree);
        let saved = tokio::task::spawn_blocking(move || record.provision())
            .await
            .unwrap_or_else(|e| Err(io::Error::other(e)))
            .map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    ApiError::new(ErrorCode::NotFound, format!("there's no folder at {}: {e}", worktree.display()))
                } else {
                    ApiError::new(ErrorCode::Worker, format!("couldn't make the workspace's temporary folder: {e}"))
                }
            })?;
        if let Err(e) = saved.offer_link(given).await {
            warn!(name: "worktree.tmp_unlinked", worktree = %worktree.display(), error = %e,
                "Couldn't link the workspace's temporary folder into .context");
        }
        // Git for Windows rejects verbatim paths in worktree add. Keep the canonical path
        // in the record and give commands the ordinary spelling when it names the same folder.
        let directory = dunce::simplified(&saved.directory);
        Ok(VARIABLES.iter().fold(given.clone(), |given, name| given.with(*name, directory)))
    }

    pub(super) async fn editor_location(
        &self,
        worktree: String,
        file: FilePath,
    ) -> Result<(PathBuf, FilePath), ApiError> {
        match file {
            FilePath::Worktree(name) => {
                let (root, path) = self.file_location(worktree, &name).await?;
                Ok((root, FilePath::Worktree(path)))
            }
            FilePath::Outside { .. } => Ok((worktree.into(), file)),
        }
    }

    /// All files can open the managed link. Use the recorded directory as the root of the usual containment
    /// checks, so a link inside it can't lead out again. Every other path stays subject to the worktree boundary.
    pub(super) async fn file_location(&self, worktree: String, name: &str) -> Result<(PathBuf, String), ApiError> {
        let worktree = PathBuf::from(worktree);
        let Some(rest) = name.strip_prefix(LINK).filter(|rest| rest.is_empty() || rest.starts_with('/')) else {
            return Ok((worktree, name.to_string()));
        };
        crate::worktree_file::relative(name)?;
        let record = Record::new(&self.config, &worktree);
        let linked = tokio::task::spawn_blocking(move || {
            record.read().ok().flatten().filter(|saved| saved.present().unwrap_or(false) && saved.linked())
        })
        .await
        .map_err(|e| ApiError::new(ErrorCode::Internal, format!("checking a temporary folder stopped: {e}")))?;
        match linked {
            Some(saved) => Ok((saved.directory, rest.trim_start_matches('/').to_string())),
            None => Ok((worktree, name.to_string())),
        }
    }

    /// Called with the worktree's move held. A failure can't undo a successful removal, but a restore must
    /// retire the old record before making the worktree, so setup can't reuse it.
    pub(super) async fn retire_temporary(&self, worktree: &Path) -> Result<(), ApiError> {
        let record = Record::new(&self.config, worktree);
        let paths = tokio::task::spawn_blocking(move || record.retire())
            .await
            .unwrap_or_else(|e| Err(io::Error::other(e)))
            .map_err(|e| {
                warn!(name: "worktree.tmp_left", worktree = %worktree.display(), error = %e,
                    "Couldn't retire the workspace's temporary folder");
                ApiError::new(ErrorCode::Worker, format!("couldn't retire the workspace's temporary folder: {e}"))
            })?;
        if !paths.is_empty() {
            self.config.deleter.start(&self.git_environment.current(), &paths);
        }
        Ok(())
    }
}

/// Commands a CLI runs can inherit less than the CLI did.
pub(super) fn required_environment(given: &Environment) -> Vec<(String, String)> {
    let mut required = crate::git_environment::required_environment(given);
    required
        .extend(VARIABLES.iter().filter_map(|&name| Some((name.to_string(), given.var(name)?.into_string().ok()?))));
    required
}
