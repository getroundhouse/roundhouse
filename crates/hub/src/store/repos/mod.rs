#[cfg(test)]
mod tests;

mod links;
pub use links::RepoToLink;
mod rows;
mod selections;
mod summaries;
pub use rows::RepoToRead;
pub(super) use rows::{ProjectColumns, RepositoryColumns, project_from_row, repository_from_row};

mod add;
pub(crate) use add::AddedProject;

mod rename;
pub(crate) use rename::{RenameKey, Renaming, SavedRename, checked_name};

mod archive;
pub(super) use archive::check_membership;
mod deletion;
pub(crate) use deletion::Deleted;
