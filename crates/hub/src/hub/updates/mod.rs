//! The feed is an outside system, so only `reading` reads it and downloads from beside it.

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
