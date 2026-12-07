use std::path::Path;

use patching::Found;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{FilePatched, TextHash};

use super::super::contents::{Held, Taken, read_once, take, until_still};
use crate::replacing::replace;
use crate::worktree_file::relative;

/// Applies the patch `hunks` to the file at `path`, by `patching::save`'s rules, as `protocol::worker::FilePatch` says.
/// The file is replaced whole, or not at all, as [`replace`] says, with what it doesn't guard. Nor is an agent's write
/// between reading the file here and replacing it, which is lost: taking that out needs a lock agents honour, which
/// nothing has. A file that doesn't hold still to be read, as [`until_still`] says, isn't written, since a patch over
/// half of a write could write over the rest of it, and the reply is [`FilePatched::NotApplied`], so the app reads the
/// file and saves again.
pub(crate) async fn patch(
    worktree: &Path,
    path: &str,
    hunks: &str,
    made_from: &TextHash,
) -> Result<FilePatched, ApiError> {
    patch_read_by(worktree, path, hunks, made_from, read_once).await
}

/// [`patch`], reading the file opened with `read`.
pub(super) async fn patch_read_by(
    worktree: &Path,
    path: &str,
    hunks: &str,
    made_from: &TextHash,
    read: impl Fn(&std::fs::File, &str) -> Result<Held, ApiError> + Send + Sync + 'static,
) -> Result<FilePatched, ApiError> {
    let (worktree, path, hunks, made_from) =
        (worktree.to_path_buf(), path.to_string(), hunks.to_string(), made_from.clone());
    let (reply, _) = until_still(move || patch_now(&worktree, &path, &hunks, &made_from, &read)).await?;
    Ok(reply)
}

/// [`patch`], once, unless the file doesn't hold still as it's read.
fn patch_now(
    worktree: &Path,
    path: &str,
    hunks: &str,
    made_from: &TextHash,
    read: impl Fn(&std::fs::File, &str) -> Result<Held, ApiError>,
) -> Result<(FilePatched, bool), ApiError> {
    relative(path)?;
    let file = crate::worktree_file::find(worktree, path)?;
    let permissions = std::fs::metadata(&file).map_err(|e| failed(path, &e))?.permissions();
    let Taken { held, still } = take(&file, path, read)?;
    if !still {
        return Ok((FilePatched::NotApplied, false));
    }
    let found = match &held {
        Held::Text(bytes) => Found::Text { bytes, read_only: permissions.readonly() },
        Held::TooBig(_) => Found::TooBig,
        Held::Image(..) | Held::Video(..) | Held::Binary => Found::NotText,
    };
    let saved = patching::save(path, found, hunks, made_from)?;
    if let Some(after) = saved.write {
        replace(&file, after.as_bytes(), Some(permissions)).map_err(|e| failed(path, &e))?;
    }
    let mut reply = saved.reply;
    // As a read gives none.
    if let FilePatched::Applied { version } = &mut reply
        && crate::worktree_file::ends_in_a_link(worktree, path, &file)
    {
        *version = None;
    }
    Ok((reply, true))
}

/// Worded for a person, after "Couldn't save: ".
fn failed(path: &str, e: &std::io::Error) -> ApiError {
    ApiError::new(ErrorCode::Worker, format!("{path} can't be written: {e}"))
}
