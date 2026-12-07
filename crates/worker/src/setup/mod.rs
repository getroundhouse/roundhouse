//! What a repository says to do as a workspace of it is set up and archived: its settings files, the ignored files
//! copied into a new worktree, and its scripts.

mod files;
mod scripts;
mod settings;
#[cfg(test)]
mod tests;

pub use files::copy_local_files;
pub use scripts::{append_log, read_log_tail, run_script, setup_log_path};
pub use settings::{ProviderKind, Settings, load_settings};
