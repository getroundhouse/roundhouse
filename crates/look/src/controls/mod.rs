//! Each size leaves a little more room around a button's words and icon than the kit's own sizes do.

#[cfg(test)]
mod tests;

mod button;
mod kinds;
mod select;
mod shows;
mod sizing;
mod stop;
pub use button::{Button, MenuButton, Side, button, glyph_button, icon_button};
pub use kinds::ButtonKind;
pub(crate) use kinds::filled_states;
pub use select::select;
pub use sizing::Sizing;
pub use stop::stop_button;
pub(crate) use stop::stop_with;
