mod examples;
mod row;

#[cfg(test)]
mod tests;

#[cfg(any(feature = "testing", test))]
pub use examples::diagnostic_examples;
pub(crate) use examples::example_rows;
pub(crate) use row::{bar, copy, details, field, line, under_row};
