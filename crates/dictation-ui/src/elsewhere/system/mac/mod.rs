//! What a Mac does for dictating into other apps: hearing keys pressed anywhere, reading the app in front and its
//! field, and putting text in.

mod accessibility;
mod clipboard;
mod inserting;
mod watch;

pub(crate) use accessibility::target;
pub use accessibility::{accessibility, ask_for_accessibility};
pub(crate) use inserting::{insert, put_back};
pub(crate) use watch::watch;
