//! A status mark's fan where it's small, with two rows around a heavier turntable, since four rows' dots are too fine
//! to tell apart there.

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
