//! The latest row can move on the way, as more arrives and the rows passed turn out other heights than guessed, so each
//! frame moves by a share of what it finds is left, as `look::motion::Scrolling` says, rather than toward a place
//! worked out as it set off.

#[cfg(test)]
use super::State;

#[cfg(test)]
mod tests;

mod jumping;
