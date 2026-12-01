use code::code;

mod code;

mod painting;
pub(super) use painting::{Drawing, FOLD, SIGN, row};

#[cfg(test)]
mod tests;

#[cfg(test)]
use painting::BETWEEN_ARROWS;
pub(super) use painting::gutter;
