mod code_view;
mod editing;
mod finding;
mod linked_line;
mod showing;
mod side;
#[cfg(test)]
mod side_by_side;
#[cfg(test)]
mod side_by_side_ends;
#[cfg(test)]
mod side_by_side_wrapping;
#[cfg(test)]
mod tests;
pub use code_view::{CodeView, LongLines};
pub use editing::{CodeViewEvent, Replacement};
pub(crate) use showing::Edits;
