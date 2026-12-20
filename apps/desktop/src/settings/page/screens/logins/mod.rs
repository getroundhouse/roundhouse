mod accounts;
mod details;
mod forms;
mod lists;
mod preferences;
mod status;
mod usage;

pub use accounts::{AgentAction, AgentPage, Agents, Login, MachineLogin};
pub use forms::AccountForm;

use super::super::agents::words;
use super::super::{layout, rows};
use super::{Handle, navigation};

#[cfg(test)]
mod tests;
