//! What's being designed and isn't decided, built as it would be, for boards only. Nothing but a board uses it, and a
//! board uses each piece of it, as the policy tests hold, so what's chosen moves out of here and the rest is deleted.

mod brand;
mod chips;
mod rows;
mod select;
mod undecided;
mod well;

pub use brand::{Lockup, lockup};
pub use chips::{ProposalStands, chip_with_signal, proposal_chip, small_chip_with_signal};
pub use rows::{Pictured, Slot, checkbox, doing_row, owned_by, row_failed, row_of, row_warned};
pub use select::select;
pub use undecided::Undecided;
pub use well::{captioned, search_row, well, well_rows, well_rule};
