//! A hub as a view holds it, kept over every connection its [`Link`](crate::link::Link) makes, so no view is handed
//! a connection to pass on when there's a new one.

mod chats;
pub use chats::SelectedChat;
mod file_diff;
mod handle;
mod in_use;
mod kept;
#[cfg(any(test, feature = "testing"))]
mod on_hub;
#[cfg(test)]
mod tests;

#[cfg(any(test, feature = "testing"))]
pub use handle::LinkHeld;
pub use handle::{Hub, Round};
pub(crate) use kept::Kept;
#[cfg(any(test, feature = "testing"))]
pub use on_hub::OnHub;
