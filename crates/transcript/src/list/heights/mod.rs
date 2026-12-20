//! A row's height is kept, not worked out again, so nothing here costs more for a longer session than finding a place
//! in it does. One measured at another width keeps the height it had, which is a better guess than the average, until
//! it's drawn again.

#[cfg(test)]
use gpui_kit::px;

#[cfg(test)]
mod tests;

mod measurements;
pub(super) use measurements::Heights;
#[cfg(test)]
use measurements::{FIRST_GUESS, LEAST_GUESS, count};
