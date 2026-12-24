//! [`UnsavedEdit`] turns typing, reads and save replies into [`Step`]s for the editor.
//! The editor keeps the lines and decides where to go when they're saved. It submits each
//! [`ToSave`] to the app runtime and makes each [`ToMerge`] off the UI thread.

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
