//! The hub counts matches in transcript order. Only the selected item needs to be loaded.

mod bar;
mod count;
mod stepping;
mod stretch;
#[cfg(any(test, feature = "testing"))]
mod testing;

#[cfg(test)]
mod pages;
#[cfg(test)]
mod tests;

mod query;
pub(crate) use query::Finding;
#[cfg(test)]
use query::first_match;
pub(super) use stepping::in_view;
