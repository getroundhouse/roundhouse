use std::path::Path;

use patching::Found;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{FilePatched, TextHash};

use super::super::contents::{Held, read_found};
use crate::replacing::replace;
use crate::worktree_file::relative;

/// Applies the patch `hunks` to the file at `path`, by `patching::save`'s rules, as `protocol::worker::FilePatch` says.
/// The file is replaced whole, or not at all, as [`replace`] says, with what it doesn't guard. Nor is an agent's write
/// between reading the file here and replacing it, which is lost: taking that out needs a lock agents honour, which
/// nothing has.
pub(crate) fn patch(worktree: &Path, path: &str, hunks: &str, made_from: &TextHash) -> Result<FilePatched, ApiError> {
    relative(path)?;
    let file = crate::worktree_file::find(worktree, path)?;
    let permissions = std::fs::metadata(&file).map_err(|e| failed(path, &e))?.permissions();
    let held = read_found(&file, path)?;
    let found = match &held {
        Held::Text(bytes) => Found::Text { bytes, read_only: permissions.readonly() },
        Held::TooBig(_) => Found::TooBig,
        Held::Image(..) | Held::Video(..) | Held::Binary => Found::NotText,
    };
    let saved = patching::save(path, found, hunks, made_from)?;
    if let Some(after) = saved.write {
        replace(&file, after.as_bytes(), Some(permissions)).map_err(|e| failed(path, &e))?;
    }
    Ok(saved.reply)
}

/// Worded for a person, after "Couldn't save: ".
fn failed(path: &str, e: &std::io::Error) -> ApiError {
    ApiError::new(ErrorCode::Worker, format!("{path} can't be written: {e}"))
}
