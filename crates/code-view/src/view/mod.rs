mod code_view;
mod editing;
mod finding;
mod showing;
mod side;
#[cfg(test)]
mod side_by_side;
#[cfg(test)]
mod tests;
pub use code_view::CodeView;
pub use editing::{CodeViewEvent, Replacement};
pub(crate) use showing::Edits;
