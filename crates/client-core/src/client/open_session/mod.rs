pub use search::{Search, Searched, Stretch};

#[cfg(test)]
use super::follow::FollowError;

mod search;
mod source;

#[cfg(test)]
pub(super) mod tests;

mod loading;
pub use loading::{OpenSession, View};
use source::read_range;
