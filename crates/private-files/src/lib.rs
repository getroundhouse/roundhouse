//! Files and directories only this user can open. The hub, `local-hub`, `agents` and `worker` all make them,
//! and none of them may depend on another, so this is its own small crate.
//!
//! On Windows these do no more than std: what's created takes its folder's permissions, which under a user's profile
//! keep other users out.

pub mod managed_clones;
mod replacing;
mod syncing;

#[cfg(test)]
mod tests;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

pub use replacing::{replace, write_unless_there};
pub use syncing::sync_dir;
#[cfg(unix)]
pub use unix::{create_dir, create_dir_all, file_options, program_options, restrict};
#[cfg(windows)]
pub use windows::{create_dir, create_dir_all, file_options, program_options, restrict};
