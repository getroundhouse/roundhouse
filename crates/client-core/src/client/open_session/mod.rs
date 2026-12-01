#[cfg(test)]
use super::follow::FollowError;
pub use search::{Search, Searched, Stretch};

mod search;
mod source;

#[cfg(test)]
pub(super) mod tests;

mod loading;
pub use loading::{OpenSession, View};
use source::read_range;
