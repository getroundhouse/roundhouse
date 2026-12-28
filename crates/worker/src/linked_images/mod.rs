//! The images and videos an agent's text points to, sent to the hub beside the text, so every client
//! draws what it showed when it was written.

#[cfg(test)]
mod tests;

mod keeping;

#[cfg(test)]
use keeping::keep;
pub(crate) use keeping::{keep_in, may_link_images};
