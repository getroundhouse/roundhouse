use std::io;
use std::path::{Component, Path, PathBuf};

use protocol::client::{ApiError, ErrorCode};
use protocol::model::FilePath;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Last {
    Followed,
    /// A link that ends the path is taken as itself, as git takes a link it tracks, so it's inside the worktree once
    /// the folders on the way are, and needn't be there.
    AsItself,
}

/// Refused unless written as a list of the worktree's files gives it: names between single slashes, from the top, with
/// no `.`, `..` or empty name.
pub(crate) fn relative(path: &str) -> Result<(), ApiError> {
    let names = path.split('/').all(|name| !matches!(name, "" | "." | ".."));
    let parts = Path::new(path).components();
    if !names || !parts.into_iter().all(|part| matches!(part, Component::Normal(_))) {
        return Err(ApiError::new(ErrorCode::InvalidRequest, format!("{path} isn't a path in the worktree")));
    }
    Ok(())
}

/// `path` is absolute or relative to `worktree`.
pub(crate) fn find(worktree: &Path, path: &str) -> Result<PathBuf, ApiError> {
    regular(inside(worktree, path, Last::Followed)?, path)
}

/// An absolute name can come from a click or an image embedded in an agent reply. A name under the worktree
/// still has to stay there, even if another spelling of the root is used (such as /tmp on a Mac).
pub(crate) fn explicit(worktree: &Path, path: &str) -> Result<PathBuf, ApiError> {
    let named = Path::new(path);
    if !named.is_absolute()
        || path.starts_with("//")
        || named.components().any(|part| match part {
            Component::ParentDir => true,
            Component::Prefix(prefix) => !matches!(prefix.kind(), std::path::Prefix::Disk(_)),
            Component::RootDir | Component::CurDir | Component::Normal(_) => false,
        })
    {
        return Err(ApiError::new(ErrorCode::InvalidRequest, format!("{path} isn't an absolute local file path")));
    }
    let root = worktree_root(worktree)?;
    let found = canonical(named, path)?;
    if !found.starts_with(&root)
        && named.ancestors().skip(1).any(|parent| {
            parent == worktree || parent == root || parent.canonicalize().is_ok_and(|dir| dir.starts_with(&root))
        })
    {
        return Err(ApiError::new(ErrorCode::InvalidRequest, format!("{path} leads outside the worktree")));
    }
    regular(found, path)
}

fn regular(found: PathBuf, path: &str) -> Result<PathBuf, ApiError> {
    if !found.is_file() {
        return Err(ApiError::new(ErrorCode::InvalidRequest, format!("{path} isn't a file")));
    }
    Ok(found)
}

/// Resolve the destination afresh on every read and save. Only a worktree file can have a version in the diff.
pub(crate) fn for_editor(worktree: &Path, target: &FilePath) -> Result<(PathBuf, bool), ApiError> {
    match target {
        FilePath::Worktree(path) => {
            relative(path)?;
            let found = find(worktree, path)?;
            let versioned = !ends_in_a_link(worktree, path, &found);
            Ok((found, versioned))
        }
        FilePath::Outside { absolute } => Ok((explicit(worktree, absolute)?, false)),
    }
}

/// Whether `found`, where [`find`] found `path`, is reached through a link that ends `path`, which a summary of the
/// worktree's changes gives the version of the link, not of what it leads to. Taken to be, where it can't be told.
fn ends_in_a_link(worktree: &Path, path: &str, found: &Path) -> bool {
    inside(worktree, path, Last::AsItself).map_or(true, |itself| itself != found)
}

pub(crate) fn find_folder(worktree: &Path, path: &str) -> Result<PathBuf, ApiError> {
    let found = inside(worktree, path, Last::Followed)?;
    if !found.is_dir() {
        return Err(ApiError::new(ErrorCode::InvalidRequest, format!("{path} isn't a folder")));
    }
    Ok(found)
}

/// `NotFound` where a folder on the way isn't there, or, with the last followed, the last isn't.
pub(crate) fn inside(worktree: &Path, path: &str, last: Last) -> Result<PathBuf, ApiError> {
    let root = worktree_root(worktree)?;
    let named = root.join(path);
    let found = match last {
        Last::Followed => canonical(&named, path)?,
        Last::AsItself => {
            let (Some(folder), Some(name)) = (named.parent(), named.file_name()) else {
                return Err(ApiError::new(ErrorCode::InvalidRequest, format!("{path} names no file")));
            };
            canonical(folder, path)?.join(name)
        }
    };
    if !found.starts_with(&root) {
        return Err(ApiError::new(ErrorCode::InvalidRequest, format!("{path} isn't in the worktree")));
    }
    Ok(found)
}

fn worktree_root(worktree: &Path) -> Result<PathBuf, ApiError> {
    worktree.canonicalize().map_err(|e| ApiError::new(ErrorCode::Worker, format!("the worktree can't be found: {e}")))
}

fn canonical(named: &Path, path: &str) -> Result<PathBuf, ApiError> {
    match named.canonicalize() {
        Ok(found) => Ok(found),
        // A folder on the way that's a file now, as much as one that's gone, means it isn't there any more.
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
            Err(ApiError::new(ErrorCode::NotFound, format!("{path} isn't there")))
        }
        // A name no file can have, such as one with a NUL in it, or one too long to be a name.
        Err(e) if matches!(e.kind(), io::ErrorKind::InvalidInput | io::ErrorKind::InvalidFilename) => {
            Err(ApiError::new(ErrorCode::InvalidRequest, format!("{path} can't be found: {e}")))
        }
        Err(e) => Err(ApiError::new(ErrorCode::Worker, format!("{path} can't be found: {e}"))),
    }
}
