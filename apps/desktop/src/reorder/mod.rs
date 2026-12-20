//! Each row that moves slides to its new place, so it's plain where it went, and the order holds still while someone
//! is using the list, so a row doesn't move out from under a click.

mod hold;
mod list;
mod places;

#[cfg(any(test, feature = "testing"))]
pub(crate) use hold::HOLDS_FOR;
pub(crate) use hold::{Hold, hears_the_pointer, hold_while_open, keep_held};
pub(crate) use list::{Drawn, list};
pub(crate) use places::{Arrangement, Places};
