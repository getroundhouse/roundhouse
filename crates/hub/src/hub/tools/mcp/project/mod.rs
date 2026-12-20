#[cfg(test)]
mod tests;

mod updating;
pub(super) use updating::{UPDATE, change, update};
mod reading;
#[cfg(test)]
use reading::describe;
pub(super) use reading::{NAME, call, definition};
