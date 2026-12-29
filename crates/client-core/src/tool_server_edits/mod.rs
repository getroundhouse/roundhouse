//! Nothing of it is sent until the person sends it, so it's worked out here rather than recorded by the hub.

#[cfg(test)]
mod tests;

mod edit;
mod typed;
mod words;

pub use edit::{Edit, Sent};
pub use typed::{Does, Typed, TypedAuth, Way};
pub use words::{NameConflict, SIGN_IN_TO_SAVE, key_says, name_conflict, way_says};
