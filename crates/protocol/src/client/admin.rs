use serde::{Deserialize, Serialize};

use crate::model::AgentDescription;

#[derive(Clone, Copy, Debug)]
pub struct HubStatus;

/// Stops its workers too. Agents resume on the next prompt.
#[derive(Clone, Copy, Debug)]
pub struct HubShutdown;

/// Stops the hub only if that cuts nothing off, as [`HubStatus::is_idle`] says. The hub decides as it stops, so
/// nothing can start between a client seeing it idle and stopping it. A busy hub refuses with `Conflict`.
///
/// [`HubStatus::is_idle`]: super::HubStatus::is_idle
#[derive(Clone, Copy, Debug)]
pub struct HubShutdownIfIdle;

/// Leaves the workers running, for the next hub to connect to again, after waiting for running setup scripts and
/// requests under way. Only a hub whose status says
/// [`keeps_workers`](super::HubStatus::keeps_workers) knows it.
#[derive(Clone, Copy, Debug)]
pub struct HubRestart;

/// Goes at client protocol 8. Clients on 6 report activity on the JSON control stream.
///
/// Whether someone could be working in the client that sent it, which holds back a hub that updates itself. A
/// connection is in use until its client says otherwise, so one that never says, such as the command line or a client
/// from before this, holds it back for as long as it's connected. Said again after each hello, since it's the
/// connection's. A hub from before this answers `Unsupported`, which changes nothing.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientInUse {
    pub in_use: bool,
}

/// It doesn't change while the hub runs, so a client asks once a connection.
#[derive(Clone, Copy, Debug)]
pub struct AgentList;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Agents {
    pub agents: Vec<AgentDescription>,
}
