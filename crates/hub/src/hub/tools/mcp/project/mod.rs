#[cfg(test)]
mod tests;

mod configuring;
pub(super) use configuring::{CONFIGURE, FORMERLY, changing, configure, renamed};
mod reading;
#[cfg(test)]
use reading::describe;
pub(super) use reading::{NAME, call, definition};
