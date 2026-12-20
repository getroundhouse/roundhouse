//! Each prompt adds its files, then waits its turn in its chat's line, so a chat's prompts are recorded in the order
//! written though an earlier one is still adding a large file.

#[cfg(test)]
use protocol::model::Seq;

#[cfg(test)]
use crate::attachments::FileToSend;
#[cfg(test)]
use crate::client::{ClientError, Connection, OpenSession};

#[cfg(test)]
mod tests;

mod delivery;
pub use delivery::{NotTaken, Taking, Written};
