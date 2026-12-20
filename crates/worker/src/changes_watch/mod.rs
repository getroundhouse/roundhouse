//! Watching a worktree's files, so its hub has the change summary within a moment of any change. Only files git doesn't
//! ignore wake it, and it's read every few minutes too, in case the OS missed something.

#[cfg(any(target_os = "linux", test))]
mod each_folder;
#[cfg(any(not(target_os = "linux"), test))]
mod from_the_top;
mod heard;
mod ignored;
mod system;
#[cfg(test)]
mod tests;
mod watching;

pub(crate) use watching::{Watched, watch};
