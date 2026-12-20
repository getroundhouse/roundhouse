//! GitHub takes an app's manifest only as a form posted to it, so the app serves a page on `127.0.0.1` that posts it.

mod listening;
mod page;
mod under;

#[cfg(any(test, feature = "testing"))]
pub mod browsing;
#[cfg(test)]
mod tests;

pub(crate) use listening::{Bound, Ended};
pub(crate) use under::{NotAnOrganization, Organization, Under};
