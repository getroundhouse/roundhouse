//! A view draws what [`AddProject`] holds, passes on what's typed and picked, and asks the hub what it says to ask.

mod adding;
mod listed;
mod picking;
mod seen_by;

pub use adding::{AddProject, Ask, Pause, PickedRepository, SEARCH_PAUSE, Turn};
pub use listed::Listed;
pub use picking::{Stepped, Toward};
pub use seen_by::{accounts_connected, who_can_see};

#[cfg(test)]
mod tests;
