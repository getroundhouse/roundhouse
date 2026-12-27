//! The worker gives `.context/`, and each folder of it the worker writes to, a `.gitignore` that ignores everything,
//! itself included, so nothing there shows as a change. A `.gitignore` the repository keeps there is kept instead, so
//! `.context/attachments/` has its own `.gitignore` too. Nothing else in `.context/` is touched, since agents and the
//! repository keep other files there.

#[cfg(test)]
use std::io;

pub(crate) use agents::ContextFolder as Folder;

#[cfg(test)]
mod tests;
