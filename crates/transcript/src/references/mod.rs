//! A number alone, such as `#1021`, isn't one, since what it's the number of can't be told. The transcript tells the
//! hub which it draws, and the hub reads those again once what it has is a minute old, and sends what changes.
//!
//! What's selected, copied and found of one is the link's words, as the agent wrote them, since the title is the app's.

mod addresses;
mod book;
mod card;
mod drawing;
mod kept;
mod reading;
#[cfg(test)]
mod tests;

pub(crate) use addresses::may_link;
pub(crate) use drawing::{drawing, kind_and_state, pull_request_state};
pub(crate) use kept::References;
#[cfg(test)]
pub(crate) use reading::parsed_at;
pub(crate) use reading::{Seen, named, reading, seen_in};
