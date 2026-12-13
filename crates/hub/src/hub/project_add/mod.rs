//! An add stays in memory by request ID until its worker finishes. Only a completed project reaches the records.

mod adding;
mod checking;
mod names;

pub(super) use adding::Attempt;

#[cfg(test)]
mod tests;
