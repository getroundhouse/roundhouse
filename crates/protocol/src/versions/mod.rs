//! Which versions of a protocol each side speaks, and the one two sides use, as `docs/principles/versions.md` says.

#[cfg(test)]
mod tests;

mod supported;
pub use supported::Versions;
