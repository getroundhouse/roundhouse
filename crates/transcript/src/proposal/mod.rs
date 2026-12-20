//! The page is drawn whole, since a proposal is at most 128 KiB, so it scrolls by GPUI's own handle, and `page` does
//! for it what the chat's list does for its rows' texts.

#[cfg(test)]
mod tests;

mod answering;
mod bar;
mod dictating;
mod document;
mod held;
mod view;
mod written;

pub use answering::ProposalEvent;
pub use view::{ICON, ProposalView};
