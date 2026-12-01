//! The kit draws a paragraph that's only an image at its own width, but an image in a paragraph with text in it at the
//! height of the text, and the space between two images is text to it. So each image written one after another is made
//! a paragraph of its own before the kit parses it. The hub keeps the text as it was written.

#[cfg(test)]
mod tests;

mod boundaries;

pub(crate) use boundaries::images_apart;
#[cfg(test)]
use boundaries::{an_image_may_follow_another, is_image, is_space};
