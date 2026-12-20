//! The hub makes the workspace from what it keeps of the dialog, files and all, once that's kept.

#[cfg(test)]
use client_core::{ClientError, FileToSend};
#[cfg(test)]
use protocol::client::new_workspace::{NewWorkspaceMade, UnsentPrompt};
#[cfg(test)]
use protocol::prompt::Prompt;

#[cfg(test)]
use crate::new_workspace::Request;

#[cfg(test)]
mod tests;

mod creation;
#[cfg(test)]
pub(super) use creation::Step;
pub(super) use creation::{GivenBack, Made, Unsent, taken};
