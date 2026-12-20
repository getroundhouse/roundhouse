//! What the program reads for a key depends on the modes it has set, which only a copy of what it wrote knows.

mod encoding;
#[cfg(test)]
mod tests;

pub(super) use encoding::Typing;
