//! Of two copies of one record or observation, the newer is kept whichever arrives first, a removal drops an older
//! copy, and a level's list drops what it lacks of that level unless the copy held is newer. Revisions are compared on
//! one connection alone.

#[cfg(test)]
mod tests;

mod held;
mod kinds;
pub(super) use held::{ByRevision, Revised};
