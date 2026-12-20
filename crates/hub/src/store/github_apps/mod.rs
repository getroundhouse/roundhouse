//! The key is never in the database, and what GitHub calls the app, its owner and its bot the hub only observes.

#[cfg(test)]
mod tests;

mod rows;
pub(crate) use rows::GithubAppMaking;
pub(super) use rows::github_apps;
