//! The colours that belong together, with the shape and response each calls for.

#[cfg(test)]
mod tests;

mod actions;
mod fields;
mod palette;
mod samples;

pub use actions::{action_values, choice_values, main_action};
pub use fields::field_focus;
pub use palette::Surfaces;
pub use samples::{panel, surface_values};
