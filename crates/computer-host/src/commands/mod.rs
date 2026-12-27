//! Commands an approved request runs on this computer, as the person logged in here.

mod output;
mod running;
mod shell;
mod starting;
#[cfg(test)]
mod tests;

pub use starting::Commands;
pub(crate) use starting::Prepared;
