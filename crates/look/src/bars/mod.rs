#[cfg(test)]
mod tests;

mod bar;
mod kinds;
pub use bar::{Bar, bar};
pub use kinds::BarKind;
