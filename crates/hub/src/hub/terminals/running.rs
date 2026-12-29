//! What a workspace's worker says it runs, which is what the hub has records of.

use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, HubNotice};
use protocol::model::{RecordKey, Terminal, TerminalId, WorkspaceId};
use protocol::terminal::TerminalExit;
use protocol::worker::terminals::{RunningTerminal, TerminalChange, TerminalStop, TerminalsClient};
use rrpc::Update;
use tokio::sync::{MutexGuard, oneshot};
use tokio::time::timeout;
use tracing::{Instrument as _, warn};

use super::open_terminals::Open;
use super::screens::Watch;
use crate::hub::Hub;
use crate::store::Store;
use crate::worker_link::{WorkerLink, failed};

/// Whoever waits for the worker goes on without its terminals after this. They're given records once it lists them.
const LISTED_WITHIN: Duration = Duration::from_secs(5);

type Changing<'a> = MutexGuard<'a, ()>;

impl Hub {
    /// Follows the worker's terminals for this connection. The count is unknown if the connection or the wait ends
    /// before the first list.
    pub(crate) async fn terminals_taken_up(
        self: &Arc<Self>,
        id: &WorkspaceId,
        link: &Arc<WorkerLink>,
    ) -> Option<usize> {
        // Before anything of an older connection's list can come after this one's.
        self.terminals.known.lock().follow(id, link.id());
        let (listed, first) = oneshot::channel();
        tokio::spawn(self.clone().follow_terminals(id.clone(), link.clone(), listed).in_current_span());
        // On a failed read, the sender can drop before follow_terminals closes the link. Only a list or the
        // connection ending lets recovery decide whether to wait for the next dial.
        let listed = async {
            tokio::select! {
                Ok(count) = first => Some(count),
                _ = link.closed() => None,
            }
        };
        timeout(LISTED_WITHIN, listed).await.unwrap_or_default()
    }

    /// Only once the worker itself has gone, since its shells outlast a connection.
    pub(crate) async fn terminals_lost(&self, id: &WorkspaceId) {
        let changing = self.terminals.changing.lock().await;
        let gone: Vec<_> = {
            let mut known = self.terminals.known.lock();
            known.follow_none(id);
            known.in_workspace(id).map(|open| open.record.id.clone()).collect()
        };
        for terminal in gone {
            self.terminal_gone(&changing, &terminal, TerminalExit { code: None }).await;
        }
    }

    async fn follow_terminals(self: Arc<Self>, id: WorkspaceId, link: Arc<WorkerLink>, listed: oneshot::Sender<usize>) {
        if let Err(error) = self.read_terminals(&id, &link, listed).await
            && link.is_open()
        {
            warn!(
                name: "terminal.list_lost",
                workspace_id = %id,
                error = error.message,
                "Couldn't follow which terminals a worker runs, so it's made to dial again"
            );
            link.close();
        }
    }

    async fn read_terminals(
        self: &Arc<Self>,
        id: &WorkspaceId,
        link: &Arc<WorkerLink>,
        listed: oneshot::Sender<usize>,
    ) -> Result<(), ApiError> {
        let read = link.service::<TerminalsClient>()?.running().watch().await.map_err(failed)?;
        let (running, mut updates) = read.into_parts();
        // An error only means whoever took up the connection has stopped waiting.
        let _ = listed.send(self.terminals_listed(id, link, running).await);
        loop {
            match updates.next().await.map_err(failed)? {
                Update::Replace(running) => {
                    self.terminals_listed(id, link, running).await;
                }
                Update::Value(change) => self.terminal_changed(id, link, change).await,
                Update::Progress => {}
            }
        }
    }

    async fn terminals_listed(
        self: &Arc<Self>,
        id: &WorkspaceId,
        link: &Arc<WorkerLink>,
        running: Vec<RunningTerminal>,
    ) -> usize {
        let changing = self.terminals.changing.lock().await;
        let gone: Vec<_> = {
            let known = self.terminals.known.lock();
            if !known.follows(id, link.id()) {
                return 0;
            }
            let runs = |record: &Terminal| running.iter().any(|running| running.terminal == record.id);
            known.in_workspace(id).map(|open| &open.record).filter(|record| !runs(record)).cloned().collect()
        };
        for record in gone {
            self.terminal_gone(&changing, &record.id, TerminalExit { code: None }).await;
        }
        for running in &running {
            self.terminal_runs(&changing, id, link, running).await;
        }
        // The connection their screens were read on may have gone.
        for running in &running {
            self.read_screen_again(&running.terminal);
        }
        running.len()
    }

    async fn terminal_changed(self: &Arc<Self>, id: &WorkspaceId, link: &Arc<WorkerLink>, change: TerminalChange) {
        let changing = self.terminals.changing.lock().await;
        if !self.terminals.known.lock().follows(id, link.id()) {
            return;
        }
        match change {
            TerminalChange::Started(running) => self.terminal_runs(&changing, id, link, &running).await,
            TerminalChange::Ended { terminal, exit } => {
                if self.terminals.record(&terminal).is_some_and(|record| record.workspace_id == *id) {
                    self.terminal_gone(&changing, &terminal, exit).await;
                }
            }
        }
    }

    /// Gives it a record unless it has one. One it can't give a record ends, so no shell runs that no client can see.
    async fn terminal_runs(
        &self,
        changing: &Changing<'_>,
        workspace_id: &WorkspaceId,
        link: &WorkerLink,
        running: &RunningTerminal,
    ) {
        let RunningTerminal { terminal: id, opened_at_ms } = running;
        if let Some(had) = self.terminals.record(id) {
            if had.workspace_id != *workspace_id {
                warn!(name: "terminal.id_taken", terminal = %id, %workspace_id, "Ending a shell with another workspace's terminal's ID");
                return end_shell(link, id);
            }
            if had.opened_at_ms == *opened_at_ms {
                return;
            }
            self.terminal_gone(changing, id, TerminalExit { code: None }).await;
        }
        let opened = self.blocking(Store::next_rev).await.map(|rev| Terminal {
            id: id.clone(),
            workspace_id: workspace_id.clone(),
            opened_at_ms: *opened_at_ms,
            rev,
        });
        match &opened {
            Ok(record) => {
                let open = Open { record: record.clone(), watch: Arc::<Watch>::default() };
                self.terminals.known.lock().open.insert(id.clone(), open);
                self.notify(HubNotice::Terminal(record.clone()));
            }
            Err(e) => {
                warn!(name: "terminal.unrecorded", terminal = %id, error = e.message, "Ending a shell that couldn't be given a record");
                end_shell(link, id);
            }
        }
        self.terminals.known.lock().opened(id, workspace_id, &opened);
    }

    async fn terminal_gone(&self, _: &Changing<'_>, id: &TerminalId, exit: TerminalExit) {
        let Some(open) = self.terminals.known.lock().open.remove(id) else { return };
        open.watch.exited(exit);
        match self.blocking(Store::next_rev).await {
            Ok(rev) => self.notify(HubNotice::Removed { record: RecordKey::Terminal { id: id.clone() }, rev }),
            // Clients that miss it drop the terminal once it's not on the next list, or once it ends.
            Err(e) => {
                warn!(name: "terminal.removal_untold", terminal = %id, error = e.message, "Couldn't announce a terminal's removal");
            }
        }
    }
}

/// Its worker's list says once it has ended.
fn end_shell(link: &WorkerLink, terminal: &TerminalId) {
    // Dropping the answer leaves the worker to carry on with it.
    if let Err(e) = link.send(TerminalStop { terminal: terminal.clone() }).map(drop) {
        warn!(name: "terminal.unended", %terminal, error = e.message, "Couldn't end a shell given no record");
    }
}
