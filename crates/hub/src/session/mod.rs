//! One session, while the hub has it in memory.
//!
//! `ingest` records what the agent said, and `commands` carries out what clients ask for, on separate tasks: worker
//! replies arrive on the same stream as agent output, so if one task did both, waiting for a reply could stop the
//! output being read.

#[cfg(test)]
use protocol::event::EventBody;
#[cfg(test)]
use protocol::model::{ContextUsage, RunId, Seq, SessionStatus};

mod account_moves;
mod announcing;
mod cache;
mod carrying_on;
mod chat_settings;
mod closing;
mod commands;
mod computer_requests;
mod configuring;
mod controls;
mod conversation;
mod cover_lines;
mod decisions;
mod diagnostics;
mod execution;
mod follows;
mod had_servers;
mod ingest;
mod letting_go;
mod limits;
mod messages;
mod mode_told;
mod origin;
mod pickup;
mod progress;
mod questions;
mod queue;
mod reading_out;
mod reconnecting;
mod record;
mod reloading;
mod reports;
mod starting;
mod status;
mod switching;
#[cfg(test)]
mod tests;

pub(crate) use chat_settings::ChatSettings;
#[cfg(test)]
pub(crate) use closing::{STOP_ANSWERED_WITHIN, STOPPED_WITHIN};
pub(crate) use messages::{Item, Unready};
pub(crate) use progress::Progress;
pub(crate) use reading_out::ReadingOn;
pub(crate) use starting::Starting;

mod live;

use live::{AgentRun, LiveState, Stopping, publish};
pub(crate) use live::{CarriedOver, Live, LiveItem, LiveSession};
pub(crate) use origin::Origin;
