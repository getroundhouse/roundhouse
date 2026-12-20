use protocol::client::{ApiError, ErrorCode};
use protocol::model::{FilePatched, FileVersion, MAX_TEXT_BYTES, TextHash};

use crate::{Applied, NotApplied, Patch};

/// A worktree's file as a save finds it, by what a read would send of it.
#[derive(Clone, Copy, Debug)]
pub enum Found<'a> {
    /// Its bytes, which a read sends as text.
    Text { bytes: &'a [u8], read_only: bool },
    /// Too big to send at once, as a read says.
    TooBig,
    /// An image, a video, or bytes that aren't text, as a read says.
    NotText,
}

/// What a save makes of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub reply: FilePatched,
    /// The file's text to write in place of it, or `None` where it's already what the patch makes.
    pub write: Option<String>,
}

/// Saves the edit `hunks`, made from the text `made_from` names, to the file at `path`, as `WorkspaceFilePatch` says:
/// what to reply and what to write, or why it's refused, worded for a person after "Couldn't save: ". The worker and
/// `test-hub`'s stand-in worker both save by it, so a test of the app sees the worker's refusals.
pub fn save(path: &str, found: Found<'_>, hunks: &str, made_from: &TextHash) -> Result<Saved, ApiError> {
    let refused = |why: &str| ApiError::new(ErrorCode::InvalidRequest, format!("{path} {why}"));
    // Made by the app, so one that can't be read, or doesn't fit the text it says it was made from, is the app's
    // mistake, which the person is told of without the patch's terms.
    let made_wrongly = || ApiError::new(ErrorCode::InvalidRequest, format!("the change to {path} was made wrongly"));
    let edit = Patch::read(hunks).map_err(|_| made_wrongly())?;
    let (bytes, read_only) = match found {
        Found::Text { bytes, read_only } => (bytes, read_only),
        Found::TooBig => return Err(refused("is too big to read")),
        Found::NotText => return Err(refused("isn't text")),
    };
    // A read sends other bytes replaced, so writing that text back would replace them in the file.
    let text = std::str::from_utf8(bytes).map_err(|_| refused("isn't UTF-8 text"))?;
    // As an editor would, rather than replace a file nothing should write.
    if read_only {
        return Err(refused("is read-only"));
    }
    let (reply, after) = match edit.apply(text, made_from) {
        Ok(Applied::AsMade(after)) => {
            (FilePatched::Applied { version: Some(FileVersion::of(after.as_bytes())) }, after)
        }
        Ok(Applied::OverChanges(after)) => (FilePatched::AppliedOverChanges, after),
        Err(NotApplied::Conflict) => return Ok(Saved { reply: FilePatched::NotApplied, write: None }),
        // Only a patch made wrongly, since the file is the text it was made from.
        Err(NotApplied::Unfit) => return Err(made_wrongly()),
    };
    if after == text {
        return Ok(Saved { reply, write: None });
    }
    if u64::try_from(after.len()).unwrap_or(u64::MAX) > MAX_TEXT_BYTES {
        return Err(refused("would be too big to read once saved"));
    }
    Ok(Saved { reply, write: Some(after) })
}
