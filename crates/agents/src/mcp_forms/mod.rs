//! Translate MCP form elicitation for the agents, preserving property order and wire values.

#[cfg(test)]
mod tests;

mod wire;

pub(crate) use wire::{Elicitation, answer};
