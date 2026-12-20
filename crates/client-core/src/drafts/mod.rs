//! Keeping what's typed and not sent on the hub, so it's there after the app restarts, and in every client. One
//! thread keeps each change, one call at a time, so they reach the hub in the order they were made.

#[cfg(test)]
use protocol::model::{Draft, DraftToKeep, NewWorkspaceDraftToKeep, Rev, Session, SessionId};

#[cfg(test)]
use crate::{Connection, FileToSend};

mod keeper;
mod read_back;
mod save;
#[cfg(test)]
mod tests;

pub use read_back::{CameBack, NotReadBack, ReadBack};

mod draft_state;
pub(crate) use draft_state::PAUSE;
use draft_state::{Agreed, Counts, Request, Said, agree};
pub use draft_state::{DraftChange, DraftKey, Drafts, FilesFor, KeptDraft};
