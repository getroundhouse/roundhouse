//! What's being designed and isn't decided, built as it would be, for boards only. Nothing but a board uses it, and a
//! board uses each piece of it, as the policy tests hold, so what's chosen moves out of here and the rest is deleted.

mod brand;
mod layers;
mod list;
mod rows;
mod select;
mod surfaces;
mod undecided;
mod well;

pub use brand::{Lockup, lockup};
pub use layers::surface_layers;
pub use list::{RowState, row_sample};
pub use rows::{Pictured, Slot, checkbox, doing_row, owned_by, row_failed, row_of, row_warned};
pub use select::select;
#[cfg(any(test, feature = "testing"))]
pub use surfaces::dialog_sample;
pub use surfaces::{
    ButtonState, Choice, FieldState, Segment, Setting, ToggleValue, action_values, button_sample, checkbox_row,
    choice_values, field_focus, field_sample, name_field, stop, surface_values, switch_sample, toggle_sample,
};
pub use undecided::Undecided;
pub use well::{captioned, search_row, well, well_rows, well_rule};

pub use crate::transcript_card;

pub fn removable_file(name: &'static str) -> crate::Chip {
    crate::chip(crate::ChipKind::File, crate::ChipSize::Regular, name).on_remove("remove", |_, _, _| {})
}
