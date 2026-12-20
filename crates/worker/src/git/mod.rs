//! Worktrees and git state, by running the `git` binary, so local config, credentials and hooks behave as they do for
//! the user.

mod base_image;
pub(crate) mod blob;
pub(crate) mod branches;
mod changes;
mod children;
mod clones;
mod diff_file;
pub(crate) mod files;
pub(crate) mod ignored;
mod initial;
mod making;
mod names;
mod paths;
mod place;
mod program;
mod removal;
mod repo_url;
mod repository_variables;
#[cfg(test)]
pub(crate) mod tests;
mod worktrees;

pub use base_image::{BaseImageWorktree, make_base_image_worktree};
pub(crate) use changes::ChangeSummaries;
#[cfg(test)]
pub(crate) use changes::version_now;
pub(crate) use children::add_child_worktree;
pub(crate) use clones::{Clones, capture_archived, clone_repository, restore_archived};
pub(crate) use diff_file::diff_file;
pub(crate) use initial::{init_repository, inspect_repository, link_repository};
pub use making::prepare_workspace;
use making::{made_there, make_on_branch, make_on_new_branch};
pub use names::names_git_has;
use names::no_branch_in_the_way;
pub(crate) use paths::{nul_separated, path_for_git, path_from_git};
pub use place::Place;
pub(crate) use program::start_lookup;
pub use removal::{archive_status, remove_workspace};
pub use repo_url::repo_url;
pub(crate) use repository_variables::in_no_repository;
use worktrees::{Changing, Hold, Worktrees, held};

mod commands;

#[cfg(windows)]
pub(crate) use commands::exec_path;
use commands::{
    GitOutput, command, commit_of, compared_base, exists, git, git_error, git_failed, git_ok, git_ok_bytes, off_thread,
    ref_exists, reject_option_like, run, valid_branch_name,
};
pub use commands::{diff, restore_workspace, status, worktree_there};
pub(crate) use commands::{list_nul_separated, version};
