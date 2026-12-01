//! A server names addresses besides the one a person typed, so only `https` on the internet is fetched, but for a
//! server that's itself on this machine or a private network, which is fetched from there over `http` too.

#[cfg(test)]
mod tests;

mod caller;
pub(crate) use caller::{Answer, Caller, json};
#[cfg(test)]
use caller::{LONGEST_ANSWER, MOST_REDIRECTS};
mod reach;
pub use reach::NotFetched;
pub(crate) use reach::{Reach, url_of};
