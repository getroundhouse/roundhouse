//! The small fan: a status mark's fan where it's small, up to 32 wide at a desk. It has two rows, of 7 and 11 dots,
//! around a turntable heavier than the big fan's, since four rows' dots are too fine to tell apart there, and it's
//! laid out on the display's own pixels, so every dot is the same size and the pivot is in the middle of its ring.
//! `design/Components/Mark` draws it.

#[cfg(test)]
mod approved;
mod layout;
mod placed;
mod row;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use approved::{ONE_ROW, TWO_ROWS};
pub(crate) use placed::{SmallFan, draws};
