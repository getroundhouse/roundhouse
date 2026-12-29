//! What's being designed and isn't decided, built as it would be, for boards only. Nothing but a board uses it, and a
//! board uses each piece of it, as the policy tests hold, so what's chosen moves out of here and the rest is deleted.

mod brand;
mod chips;
mod layers;
mod list;
mod notices;
mod preview;
mod rows;
mod select;
mod surfaces;
mod toasts;
mod undecided;
mod well;

pub use brand::{Lockup, lockup};
pub use chips::removable_file;
pub use layers::surface_layers;
pub use list::{RowState, row_sample};
pub use notices::{explained_field, field_warning, invalid_field, name_taken, scrolling_name};
pub use preview::{PreviewState, preview_sample};
pub use rows::{Pictured, Slot, checkbox, doing_row, owned_by, row_failed, row_of, row_warned};
pub use select::select;
#[cfg(any(test, feature = "testing"))]
pub use surfaces::dialog_sample;
pub use surfaces::{
    ButtonState, Choice, FieldState, Segment, Setting, ToggleValue, action_values, button_sample, checkbox_row,
    choice_values, field_focus, field_sample, name_field, status_action, stop, surface_values, switch_sample,
    toggle_sample,
};
pub use toasts::{archive_toast, search_toast, toast_sample};
pub use undecided::Undecided;
pub use well::{captioned, search_row, well, well_rows, well_rule};

pub use crate::transcript_card;
