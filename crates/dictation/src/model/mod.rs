//! Dictation's model on this device, for every client: its files, downloaded once dictation is turned on, the thread
//! that hears with it, loaded once they're here, and deleting them, as [`Model`] follows the person's choice and says
//! how it stands. Each client draws that its own way, as `conversation::Voices` does for speech's model.

mod deleting;
mod downloading;
mod following;
mod loading;
mod readiness;
mod setup;
#[cfg(test)]
mod tests;

pub use deleting::NotDeleted;
pub use following::Model;
pub use loading::Load;
pub use readiness::{Failure, Readiness};
pub use setup::{KEEP_FOR, Setup};
