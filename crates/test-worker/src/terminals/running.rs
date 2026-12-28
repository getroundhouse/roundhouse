use std::collections::BTreeMap;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::TerminalId;
use protocol::terminal::{TerminalExit, TerminalPicture};
use protocol::worker::terminals::{RunningTerminal, TerminalChange};
use rrpc::{Change, Error, Feed};
use tokio::sync::broadcast;

use super::{Terminal, TerminalShows};

/// More than a test starts and ends while a reader waits.
const CHANGES: usize = 64;

pub(crate) struct TerminalsState {
    terminals: BTreeMap<TerminalId, (i64, Terminal)>,
    revision: u64,
    changes: broadcast::Sender<(u64, TerminalChange)>,
}

impl Default for TerminalsState {
    fn default() -> Self {
        Self { terminals: BTreeMap::new(), revision: 0, changes: broadcast::Sender::new(CHANGES) }
    }
}

impl TerminalsState {
    /// Changes nothing for one that runs already.
    pub(crate) fn seed(&mut self, id: TerminalId, opened_at_ms: i64, shows: &TerminalShows) {
        if self.terminals.contains_key(&id) {
            return;
        }
        self.terminals.insert(id.clone(), (opened_at_ms, Terminal::new(shows)));
        self.tell(TerminalChange::Started(RunningTerminal { terminal: id, opened_at_ms }));
    }

    pub(crate) fn end(&mut self, id: &TerminalId, exit: TerminalExit) {
        if self.terminals.remove(id).is_some() {
            self.tell(TerminalChange::Ended { terminal: id.clone(), exit });
        }
    }

    fn tell(&mut self, change: TerminalChange) {
        self.revision += 1;
        // Nobody may be reading.
        let _ = self.changes.send((self.revision, change));
    }

    pub(crate) fn running(&self) -> Feed<Vec<RunningTerminal>, TerminalChange> {
        let running = |(id, (opened_at_ms, _)): (&TerminalId, &(i64, Terminal))| RunningTerminal {
            terminal: id.clone(),
            opened_at_ms: *opened_at_ms,
        };
        Feed::new(self.terminals.iter().map(running).collect(), self.revision).follow(Changes(self.changes.subscribe()))
    }

    pub(crate) fn write_output(&mut self, id: &TerminalId, bytes: &[u8]) -> Result<(), ApiError> {
        self.terminal(id)?.write(bytes)
    }

    /// Has its readers get `picture` next, whatever the terminal shows.
    pub(crate) fn show(&mut self, id: &TerminalId, picture: TerminalPicture) -> Result<(), ApiError> {
        self.terminal(id)?.show(picture)
    }

    pub(crate) fn terminal(&mut self, id: &TerminalId) -> Result<&mut Terminal, ApiError> {
        let terminal = self.terminals.get_mut(id).map(|(_, terminal)| terminal);
        terminal.ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("stand-in worker has no terminal {id}")))
    }
}

struct Changes(broadcast::Receiver<(u64, TerminalChange)>);

impl rrpc::FeedSource<TerminalChange> for Changes {
    async fn next(&mut self) -> rrpc::Result<Change<TerminalChange>> {
        let (through, value) = self.0.recv().await.map_err(|_| Error::Lagged)?;
        Ok(Change::Value { value, through })
    }
}
