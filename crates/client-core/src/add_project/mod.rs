//! What Add project's dialog holds and decides, the same for every client: the repositories the hub's GitHub accounts
//! can see, searched as a person types and read a page at a time, the one picked from them or the address typed, and
//! adding the project by its link. A view draws what [`AddProject`] holds, passes on what's typed and picked, with the pointer or the keys, and asks
//! the hub what it says to ask.

mod adding;
mod listed;
mod picking;
mod seen_by;

pub use adding::{AddProject, Ask, Pause, SEARCH_PAUSE, Turn};
pub use listed::Listed;
pub use picking::{Stepped, Toward};
pub use seen_by::{accounts_connected, who_can_see};

#[cfg(test)]
mod tests;
