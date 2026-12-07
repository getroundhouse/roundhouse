//! What's typed in a worktree's file and not saved, and what saving it takes. No IO and no UI: [`UnsavedEdit`] takes
//! what happens, such as typing, the keyboard leaving, a save's reply or a text of the file read, and says what to do
//! next, as [`Step`]s, which whoever owns the connection and the lines does, and how it stands, as a [`State`]. So every
//! client saves by the same rules. Where the file tab goes next is the client's, which asks for a save and goes once
//! the state says it's saved.
//!
//! Making a patch, and merging an edit with a newer text, diff two texts, which can take as long as half a second for a
//! text rewritten whole. So each is a job, [`ToSave`] or [`ToMerge`], that a caller makes off the thread that draws, as
//! [`crate::Hub::save_edit`] makes a save, and a merge is given back to be taken only if nothing was typed since.

#[cfg(test)]
mod tests;

mod answers;
mod asking;
mod edit;
mod jobs;
mod steps;
pub use answers::Read;
pub use edit::{Ticket, UnsavedEdit};
pub use jobs::{Merge, ToMerge, ToSave};
pub use steps::{Blocked, Choice, Landed, ReadIn, State, Step, Steps};
