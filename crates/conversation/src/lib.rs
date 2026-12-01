//! Conversation mode's voice on this device, for every client. What to read, and what to tell the hub, is
//! `client-core`'s, so this is only the join.

#![warn(clippy::wildcard_enum_match_arm)]

mod conversations;
mod voices;

pub use conversations::Conversations;
pub use phonon::Speed;
pub use voices::{FILES, Spoken, Voices};
