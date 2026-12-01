//! Each client draws a diagram from its text, so nothing is stored, and the hub and the agent never see the picture.
//! One that can't be drawn, such as one with a mistake in it, is drawn as the code block it was written as.

mod drawing;
mod measuring;
mod palette;

#[cfg(test)]
mod tests;

pub(crate) use drawing::{LANGUAGE, is_diagram, svg};
pub(crate) use palette::Palette;
