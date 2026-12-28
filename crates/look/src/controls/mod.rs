//! Each size leaves a little more room around a button's words and icon than the kit's own sizes do.

#[cfg(test)]
mod tests;

mod button;
pub(crate) mod compact;
mod kinds;
mod pending;
pub(crate) mod preview;
mod select;
mod shows;
mod sizing;
mod stop;
pub use button::{Button, MenuButton, Side, button, glyph_button, icon_button};
pub use compact::compact_icon_button;
pub use kinds::ButtonKind;
pub(crate) use kinds::filled_states;
pub use pending::pending_action;
pub use preview::{preview_overhang, removable_preview};
pub use select::select;
pub use sizing::Sizing;
pub use stop::stop_button;
