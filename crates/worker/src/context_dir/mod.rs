//! The worker gives `.context/`, and each folder of it the worker writes to, a `.gitignore` that ignores everything,
//! itself included, so nothing there shows as a change. A `.gitignore` the repository keeps there is kept instead, so
//! `.context/attachments/` has its own `.gitignore` too. The worker also links `.context/tmp` to the workspace's
//! temporary directory if the name is free and ignored.

#[cfg(test)]
use std::io;

pub(crate) use agents::ContextFolder as Folder;

#[cfg(test)]
mod tests;
