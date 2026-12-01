//! Drawn as the transcript's own elements rather than the kit's, so a click on one opens it over the window. The kit
//! offers each paragraph, and then each thing in it, to what [`to_read`] gives it, which takes a paragraph that's only
//! an image and an image among a paragraph's words.
//!
//! Every other image is left to the kit, which draws it and opens nothing, such as one in a link. The kit offers an
//! image with nothing to say what it's in, so what reads a paragraph, which is offered whole first, notes the images
//! among its words, and only those are taken.

#[cfg(test)]
mod tests;

mod diagrams;
mod placement;
#[cfg(test)]
use diagrams::DIAGRAM;
pub(crate) use diagrams::diagram_leaf;
#[cfg(test)]
pub(crate) use placement::taken_at;
pub(super) use placement::to_draw;
#[cfg(test)]
use placement::{ALONE, AMONG_WORDS, Holds, Pointed, in_the_middle};
pub(crate) use placement::{may_take, to_read};
