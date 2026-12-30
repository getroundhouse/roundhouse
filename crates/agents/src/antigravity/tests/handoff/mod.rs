#![cfg(test)]
//! What comes of a prompt given through `hand_off`, in the order the run reports it.

mod blocking;
mod script;
mod steering;
mod taking;

pub(super) use script::until;
