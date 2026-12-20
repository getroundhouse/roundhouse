#[cfg(test)]
mod tests;

mod count;
mod kinds;
mod lines;
pub use count::{Count, count};
pub use kinds::{CountKind, LinesKind};
pub use lines::{LinesChanged, lines_changed};
