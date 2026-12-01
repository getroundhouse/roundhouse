//! Gradium's Phonon 31m, which turns English text into speech on the CPU. It knows nothing of where the audio goes, so
//! it doesn't depend on `sound`.

#![warn(clippy::wildcard_enum_match_arm)]

mod engine;
mod files;
mod speed;

pub use engine::{Phonon, PhononError, Speech};
pub use files::MODEL;
pub use speed::Speed;
