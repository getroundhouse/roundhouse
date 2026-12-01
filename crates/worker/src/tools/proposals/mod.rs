#[cfg(test)]
mod tests;

mod calls;
mod described;
mod input;
pub(super) use calls::{GET, PROPOSE, REVISE, WITHDRAW, definitions, get, propose, revise, withdraw};
#[cfg(test)]
use described::describe;
#[cfg(test)]
use input::proposed;
