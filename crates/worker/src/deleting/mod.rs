//! Deleting goes on after the worker that started it has exited, so it's a program of its own: this build's `delete`
//! command, which runs [`delete_trees`].

#[cfg(test)]
mod tests;

mod removal;
pub use removal::{Deleter, delete_trees};
