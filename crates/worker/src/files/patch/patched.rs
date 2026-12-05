use std::path::Path;

use patching::{Applied, NotApplied, Patch};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{FileContents, FilePatched, TextHash};

use super::super::MAX_TEXT_BYTES;
use super::super::contents::{Held, read_found};
use crate::replacing::replace;
use crate::worktree_file::relative;

/// Applies the patch `hunks` to the file at `path`, as `protocol::worker::FilePatch` says. The file is replaced whole, or
/// not at all, as [`replace`] says, with what it doesn't guard. Nor is an agent's write between reading the file here
/// and replacing it, which is lost: taking that out needs a lock agents honour, which nothing has.
pub(crate) fn patch(worktree: &Path, path: &str, hunks: &str, made_from: &TextHash) -> Result<FilePatched, ApiError> {
    relative(path)?;
    let hunks = Patch::read(hunks)?;
    let file = crate::worktree_file::find(worktree, path)?;
    let text = text(&file, path)?;
    let permissions = std::fs::metadata(&file).map_err(|e| failed(path, &e))?.permissions();
    // As an editor would, rather than replace a file nothing should write.
    if permissions.readonly() {
        return Err(refused(path, "is read-only"));
    }
    let (patched, after) = match hunks.apply(&text, made_from) {
        Ok(Applied::AsMade(after)) => (FilePatched::Applied, after),
        Ok(Applied::OverChanges(after)) => (FilePatched::AppliedOverChanges, after),
        Err(NotApplied::Conflict) => return Ok(FilePatched::NotApplied),
        Err(NotApplied::Unfit) => {
            return Err(refused(path, "holds the text the patch was made from, and it doesn't fit"));
        }
    };
    if after == text {
        return Ok(patched);
    }
    if u64::try_from(after.len()).unwrap_or(u64::MAX) > MAX_TEXT_BYTES {
        return Err(refused(path, "would be too big to read once patched"));
    }
    replace(&file, after.as_bytes(), Some(permissions)).map_err(|e| failed(path, &e))?;
    Ok(patched)
}

/// Refused unless a read would send it as text, and its bytes are UTF-8, since a read sends other bytes replaced, and
/// writing that text back would replace them in the file.
fn text(file: &Path, path: &str) -> Result<String, ApiError> {
    match read_found(file, path)? {
        Held::Text(data) => String::from_utf8(data).map_err(|_| refused(path, "isn't UTF-8")),
        Held::Instead(FileContents::TooBig { .. }) => Err(refused(path, "is too big to read")),
        Held::Instead(
            FileContents::Text { .. }
            | FileContents::Image { .. }
            | FileContents::Video { .. }
            | FileContents::Binary
            | FileContents::Unknown,
        ) => Err(refused(path, "isn't text")),
    }
}

fn failed(path: &str, e: &std::io::Error) -> ApiError {
    ApiError::new(ErrorCode::Worker, format!("couldn't patch {path}: {e}"))
}

fn refused(path: &str, why: &str) -> ApiError {
    ApiError::new(ErrorCode::InvalidRequest, format!("{path} can't be patched, since it {why}"))
}
