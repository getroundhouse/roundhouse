//! A wait the hub keeps, as an MCP task whose ID is the wait's, so it outlasts the worker, the hub and the agent's
//! process. A CLI resumed from before can still ask after a wait the older `wait_for_pull_request` tool started.

#[cfg(test)]
use protocol::model::{Wait, WaitEnd, WaitUntil};
#[cfg(test)]
use serde_json::{Value, json};

#[cfg(test)]
pub(super) mod tests;

mod waiting;
pub(super) use waiting::{cancel, get};

pub(super) use waiting::{how, iso, task};
