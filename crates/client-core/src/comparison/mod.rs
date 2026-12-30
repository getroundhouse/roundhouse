//! Which changes a person is reviewing in one view of a workspace.

mod bases;
mod selection;
#[cfg(test)]
mod tests;

pub use bases::{Base, Choice, can_update, local_status, references, update};
pub use selection::{Highlight, Selection};
