//! Keep a terminal's pictures and exit together, away from the worker's numbered agent events.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use connection_rpc::feeds::Feeds;
use protocol::model::TerminalId;
use protocol::worker::WorkerFrame;
use tokio::sync::mpsc;

use super::Outgoing;

#[derive(Default)]
pub(super) struct Pictures {
    pub(super) feeds: Arc<OnceLock<Feeds>>,
    /// None keeps this terminal on control through its exit, even if a feed slot opens up.
    terminals: HashMap<TerminalId, Option<mpsc::Sender<Outgoing>>>,
}

impl Pictures {
    /// Return what still goes to the shared writer. The permit in a picture allows one on its way per terminal,
    /// so even a blocked picture leaves room for the exit.
    pub(super) fn route(&mut self, item: Outgoing) -> Option<Outgoing> {
        let Some(feeds) = self.feeds.get() else { return Some(item) };
        let sent = match item.frame.as_ref() {
            WorkerFrame::TerminalPicture { terminal, .. } => {
                let route = self
                    .terminals
                    .entry(terminal.clone())
                    .or_insert_with(|| feeds.open(2, |item: &Outgoing| item.frame.as_ref()));
                let Some(frames) = route else { return Some(item) };
                frames.try_send(item)
            }
            WorkerFrame::Terminal { terminal, .. } => {
                let Some(Some(frames)) = self.terminals.remove(terminal) else { return Some(item) };
                frames.try_send(item)
            }
            WorkerFrame::Reply { .. }
            | WorkerFrame::AgentEvent { .. }
            | WorkerFrame::AgentDelta { .. }
            | WorkerFrame::AgentRetrying { .. }
            | WorkerFrame::AgentTail { .. }
            | WorkerFrame::AgentReport { .. }
            | WorkerFrame::Ask { .. }
            | WorkerFrame::Branches { .. }
            | WorkerFrame::ChildBranches { .. }
            | WorkerFrame::Changes { .. } => return Some(item),
        };
        if sent.is_err() {
            feeds.lost();
        }
        None
    }
}
