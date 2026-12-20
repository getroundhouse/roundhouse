//! A chat has one search at the hub at a time, so a query typed a letter at a time doesn't queue a look through the
//! whole chat for each.

#[cfg(test)]
use std::ops::Range;

#[cfg(test)]
use protocol::event::SessionEvent;
#[cfg(test)]
use protocol::find::Needle;

#[cfg(test)]
use super::View;
#[cfg(test)]
use crate::session_log::Position;
#[cfg(test)]
use crate::{ClientError, Connection};

#[cfg(test)]
mod tests;

mod searching;
pub(super) use searching::{Asking, Job, Searches};
#[cfg(test)]
use searching::{LONGEST, stretches};
pub use searching::{Search, Searched, Stretch};
