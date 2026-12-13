mod buffer;
mod capture;
mod finishing;
mod hearing;
mod joins;
mod priority;
mod recording;
mod sentences;
mod thread;
mod transcript;

pub use recording::{DictationError, Ending, Recording, Update};
pub use thread::{Copied, Dictation};

#[cfg(test)]
mod tests;
