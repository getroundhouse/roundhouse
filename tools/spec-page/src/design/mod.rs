//! The design system's page. It's in the app's own colours, so each piece of a sheet sits on the colour it was drawn
//! on.

#[cfg(test)]
mod tests;

mod html;

#[cfg(test)]
use html::draw;
pub(crate) use html::write;
