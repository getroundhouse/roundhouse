//! Only the copy the hub kept, an image in the worktree that a file there points to, and a `data:` URL are drawn, not
//! an image on the web, since what an agent writes is untrusted. Each image is decoded off the main thread, and then
//! every row waiting for it is measured again, since the list keeps each row's height.
//!
//! These are kept apart from the pictures a prompt carries because the kit asks for an image from any thread, by its
//! address, so what answers has to be shared across threads.

pub mod drawings;
mod drawn;

#[cfg(test)]
pub(crate) use drawn::taken_at;
pub(crate) use drawn::{diagram_leaf, may_take, to_read};

mod loading;
mod sources;
pub(crate) use drawings::system_fonts;
pub(crate) use loading::{LinkedImages, Waiter};
pub(crate) use sources::ReadFrom;
