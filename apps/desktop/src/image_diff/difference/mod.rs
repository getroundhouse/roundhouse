//! A pixel differs when any of its channels does at all, as the gallery decides a screen no longer matches its image.
//! Only what both images cover is compared: what only one covers is set apart, since every pixel of it would count as
//! changed and say nothing about what did.

#[cfg(test)]
mod tests;

mod pixels;
mod stream;
#[cfg(test)]
pub(crate) use pixels::Place;
#[cfg(test)]
use pixels::{CELL, Changes, joined, uncovered};
pub(crate) use pixels::{Difference, colour};
