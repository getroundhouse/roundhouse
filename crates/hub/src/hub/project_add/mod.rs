//! An add stays in memory until its worker finishes. Only a completed project reaches the records.
//! A retry receipt keeps the choices that survived a partial failure.

mod adding;
mod checking;
mod creating;
mod names;
mod owners;

pub(super) use adding::Attempt;

#[cfg(test)]
mod tests;
