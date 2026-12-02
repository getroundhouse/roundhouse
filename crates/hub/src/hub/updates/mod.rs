//! The feed is an outside system, so reading it, and downloading from beside it, is `reading`'s alone.

mod looking;
mod placing;
mod reading;
#[cfg(test)]
mod release_archive;
#[cfg(test)]
mod tests;
mod unpacking;
mod updating;

pub(crate) use looking::Updates;
pub use reading::UpdateFeed;
