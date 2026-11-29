//! One session, while the hub has it in memory.
//!
//! Two tasks do the work. `ingest` records what the agent said, and `commands` carries out what
//! clients ask for, which means waiting on worker replies. They're separate because those replies
//! arrive on the same stream as agent output: if one task did both, waiting for a reply could stop
//! the output being read, and the reply behind it would never arrive.

#[cfg(test)]
use protocol::event::EventBody;
#[cfg(test)]
use protocol::model::{ContextUsage, RunId, Seq, SessionStatus};

mod account_moves;
mod cache;
mod carrying_on;
mod chat_settings;
mod commands;
mod configuring;
mod controls;
mod conversation;
mod cover_lines;
mod decisions;
mod had_servers;
mod ingest;
mod limits;
mod messages;
mod mode_told;
mod origin;
mod pickup;
mod progress;
mod queue;
mod reading_out;
mod reconnecting;
mod record;
mod reloading;
mod reports;
mod starting;
mod status;
#[cfg(test)]
mod tests;
mod waits;

pub(crate) use chat_settings::ChatSettings;
pub(crate) use messages::{Command, Item};
pub(crate) use progress::Progress;
pub(crate) use reading_out::ReadingOn;
pub(crate) use starting::Starting;

mod live;

use live::{AgentRun, LiveState, Stopping, publish};
pub(crate) use live::{CarriedOver, Live, LiveItem, LiveSession};
pub(crate) use origin::Origin;
