//! The colours that belong together, with the shape and response each calls for.

#[cfg(test)]
mod tests;

mod actions;
mod controls;
#[cfg(any(test, feature = "testing"))]
mod dialogs;
mod fields;
mod palette;
mod samples;

pub use actions::{action_values, choice_values, main_action};
pub use controls::{
    ButtonState, Choice, Segment, Setting, ToggleValue, button_sample, checkbox_row, stop, switch_sample, toggle_sample,
};
#[cfg(any(test, feature = "testing"))]
pub use dialogs::dialog_sample;
pub use fields::{FieldState, field_focus, field_sample, name_field};
pub use palette::Surfaces;
pub use samples::{panel, surface_values};
