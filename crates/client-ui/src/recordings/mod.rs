//! Dictation a person chose to keep on this device. The recording ID links the private files to the app log.

mod kept;
mod room;
mod sent;
mod writer;

#[cfg(any(test, feature = "testing"))]
pub use kept::recordings_take;
pub use kept::{Recordings, follow_the_choice, keep, keeps, observe, start};
pub use room::{DELETE, STATUS, delete, status_box};
pub use sent::sent;
