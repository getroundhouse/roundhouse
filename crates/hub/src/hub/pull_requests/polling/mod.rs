//! Background reads, a job for each token, while GitHub's count for that token leaves more than the last fifth.

mod scheduler;
#[cfg(test)]
mod tests;
pub(super) use scheduler::no_login;
