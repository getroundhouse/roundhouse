//! An add stays in memory until its worker finishes. Only a completed project reaches the records, and its request
//! ID there is what a retry finds. After a partial failure the reply has what was made, for the next try to use.

mod adding;
mod checking;
mod creating;
mod names;
mod owners;

pub(super) use adding::Additions;

#[cfg(test)]
mod tests;
