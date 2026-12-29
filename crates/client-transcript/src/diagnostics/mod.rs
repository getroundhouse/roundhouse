mod examples;
mod row;
mod title_examples;
mod titles;

#[cfg(test)]
mod tests;

pub(crate) use examples::example_rows;
#[cfg(any(feature = "testing", test))]
pub use examples::{diagnostic_examples, title_diagnostic_examples};
pub(crate) use row::{bar, copy, details, field, line, under_row};
pub use title_examples::TitleExample;
