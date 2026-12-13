//! The caller is authenticated by the worker link. Authorize each target against that caller's project.
mod chats;
#[cfg(test)]
mod diff_tests;
mod files;
mod patches;
#[cfg(test)]
mod tests;
mod transcript;
mod workspaces;
