mod buffer;
mod capture;
mod diagnostics;
mod finishing;
mod hearing;
mod joins;
mod metrics;
mod priority;
mod progress;
mod recording;
mod sentences;
mod thread;
mod transcript;

pub use diagnostics::Diagnostics;
pub use recording::{DictationError, Ending, Recording, Update};
pub use thread::{Copied, Dictation};

#[cfg(test)]
mod tests;
