//! The files a kept dictation is written as, in a folder named by its ID. The app writes them, and `speech-eval` reads
//! them.

#![warn(clippy::wildcard_enum_match_arm)]

mod file;
mod sent;
mod wav;

pub use file::{AUDIO, Device, Ended, FILE, Field, How, Inserted, InsertedBy, Kept, Said, Text, VERSION};
pub use sent::{SENT, SENT_VERSION, Sent, SentFrom, UNSENT};
pub use wav::{HEADER_BYTES, MAX_DATA_BYTES, header};
