//! Keeping the hub's machine awake while agents work. The hub does it, not a worker, since it knows what every session
//! is doing and sends queued prompts itself.

#[cfg(test)]
use std::path::PathBuf;
#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(test)]
use std::time::Duration;

#[cfg(test)]
use timing::Delays;
#[cfg(test)]
use tokio::task::JoinHandle;

#[cfg(test)]
mod tests;
mod timing;

mod inhibition;

pub(super) use inhibition::Awake;
use inhibition::Hold;
#[cfg(test)]
use inhibition::{Stimulant, hold_while};
