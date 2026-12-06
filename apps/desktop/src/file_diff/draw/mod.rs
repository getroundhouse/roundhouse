use code::code;

mod code;

mod painting;
pub(super) use painting::{Drawing, FOLD, SIGN, row};

#[cfg(test)]
mod tests;

pub(super) use painting::gutter;
#[cfg(test)]
use painting::{BETWEEN_ARROWS, arrows, unchanged};
