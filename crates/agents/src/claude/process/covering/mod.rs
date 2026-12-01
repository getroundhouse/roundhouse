//! The cover line, which the spec's conversation mode describes.

mod lately;
mod stand_in;
#[cfg(test)]
mod tests;
mod waits;

pub(super) use stand_in::Starting;
pub(super) use waits::Covering;
