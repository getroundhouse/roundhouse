//! What a hub sends and asks of a worker on the connection it was admitted on, whatever the worker is for.

mod calls;
mod following;
mod held_files;
mod link_id;
mod metrics;
mod reaching;
mod repositories;
mod serves;
mod setup;
mod state;
mod workspaces;
mod worktrees;

pub(crate) use calls::{Answered, Unanswered, WorkerCall, failed, worker_calls};
pub(crate) use following::Settings;
pub(crate) use held_files::HeldValues;
pub(crate) use link_id::WorkerLinkId;
pub(crate) use reaching::dial_unless_gone;
pub(crate) use serves::Serves;
pub(crate) use state::LinkState;

pub(crate) use crate::hub::WorkerLinkV7 as WorkerLink;
