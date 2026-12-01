#[cfg(test)]
mod tests;

mod operations;
pub(super) use operations::{
    Watches, add_child, capture_archive, names_git_has, prepare, remove, restore, there, watch_branches, watch_changes,
};
