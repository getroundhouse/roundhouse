//! Conversation mode, the same for every client. Each app does the hearing and speaking, so this does no audio.

mod bar;
mod here;
mod needs;
mod reading;
mod reading_out;
mod telling;
mod transcript;

pub use bar::{Bar, HereNow, Shows, Stage};
pub use here::Conversation;
pub use needs::{Needs, Part, Readiness};
pub use reading::Reading;
pub use reading_out::{ReadingOut, Voice};
pub use telling::{Do, FromVoice, ToHub, ToVoice, VoiceText};

#[cfg(test)]
mod tests;
