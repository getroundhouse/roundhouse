//! Locate the matches in the same parts the hub counts, with the folds that reveal each one.

mod collecting;
#[cfg(test)]
mod tests;

#[cfg(test)]
use collecting::count;
#[cfg(any(test, feature = "testing"))]
pub(crate) use collecting::of_row;
pub(crate) use collecting::{Found, in_message};
