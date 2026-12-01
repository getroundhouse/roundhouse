//! The hub's notices, leaving out any copy of a record no newer than one the feed has told of.

#[cfg(test)]
mod tests;

mod fed;
mod subscription;
mod telling;

pub(crate) use fed::Notices;
pub(super) use subscription::Feed;
