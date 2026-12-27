//! Each client draws a diagram from its text, so nothing is stored, and the hub and the agent never see the picture.
//! One that can't be drawn, such as one with a mistake in it, is drawn as the code block it was written as, with why
//! under it.

mod drawing;
mod flowchart;
mod measuring;
mod not_drawn;
mod palette;
mod still;

#[cfg(test)]
mod tests;

pub(crate) use drawing::svg;
pub(crate) use not_drawn::NotDrawn;
pub(crate) use palette::Palette;
pub use still::{StillDiagram, still_diagram};
