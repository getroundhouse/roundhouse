//! The voice on this device, for every client: conversation mode's, where what to read, and what to tell the hub, is
//! `client-core`'s, so this is only the join, and a text read aloud on its own.

#![warn(clippy::wildcard_enum_match_arm)]

mod aloud;
mod conversations;
mod voices;

pub use aloud::Aloud;
pub use conversations::Conversations;
pub use phonon::Speed;
pub use voices::{FILES, Spoken, Voices};
