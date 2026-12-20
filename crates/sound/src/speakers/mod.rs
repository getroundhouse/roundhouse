mod device;
mod failure;
mod queue;
#[cfg(test)]
mod tests;

pub use device::{Played, Speakers};
pub use failure::SpeakersError;
