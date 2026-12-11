//! A chat's helper, as its worker runs it: started, given one action at a time, and ended at a limit, so an app that
//! doesn't answer holds up only its chat.

mod running;
#[cfg(test)]
mod tests;

pub use running::{Failed, Helper, Limits};
