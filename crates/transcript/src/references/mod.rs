//! A number alone, such as `#1021`, isn't one, since what it's the number of can't be told. Each is drawn as
//! `client_ui`'s chip, which tells the hub which the transcript draws.
//!
//! What's selected, copied and found of one is the link's words, as the agent wrote them, since the title is the app's.

mod addresses;
mod drawing;
mod of_transcript;
mod reading;

pub(crate) use addresses::may_link;
pub(crate) use drawing::drawing;
pub(crate) use of_transcript::of_transcript;
#[cfg(test)]
pub(crate) use reading::parsed_at;
pub(crate) use reading::{Seen, local_links, named, reading, seen_in};
