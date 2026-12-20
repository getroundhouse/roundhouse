#[cfg(test)]
mod tests;

mod empty;
mod kinds;
mod nothing;
pub use empty::{Empty, empty};
pub use kinds::EmptyKind;
pub use nothing::{NothingToShow, nothing_to_show};
