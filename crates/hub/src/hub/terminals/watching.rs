//! A terminal's worker sends the hub pictures only while a client follows it.

use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::TerminalId;
use protocol::terminal::TerminalPicture;
use protocol::worker;
use tokio::sync::watch;
use tracing::warn;

use super::copy::{Copy, Kept, Watched};
use super::terminal_calls::not_open;
use crate::hub::tellings::Tellings;
use crate::hub::{Followed, Hub};
use crate::worker_link::WorkerLink;

#[derive(Default)]
pub(super) struct Watch {
    pub(super) copy: Mutex<Copy>,
    /// At most one telling waits behind the one under way, since each reads who follows the terminal once it has its
    /// turn. `None` while not known, since a telling didn't get its answer.
    told: Tellings<Option<bool>>,
}

impl Watch {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self { told: Tellings::new(Some(false)), ..Self::default() })
    }
}

/// Only its subscription's entry in the hub's list of who follows what counts it as watching.
pub(crate) struct Watcher {
    pub(crate) watched: watch::Receiver<Watched>,
    pub(crate) kept: Arc<Mutex<Kept>>,
}

impl Hub {
    pub(crate) fn terminal_watch(&self, id: &TerminalId) -> Result<Watcher, ApiError> {
        self.open_terminal(id)?;
        let watch = self.terminals.open.lock().get(id).map(|open| open.watch.clone()).ok_or_else(|| not_open(id))?;
        let copy = watch.copy.lock();
        Ok(Watcher { watched: copy.watched(), kept: copy.kept() })
    }

    /// An error if the worker couldn't take it, or didn't answer in time, which leaves the next telling to tell it
    /// again.
    async fn terminal_watching(&self, id: &TerminalId) -> Result<(), ApiError> {
        let Some(watch) = self.terminals.open.lock().get(id).map(|open| open.watch.clone()) else { return Ok(()) };
        let mut told = watch.told.turn().await;
        let Ok((_, link)) = self.open_terminal(id) else { return Ok(()) };
        // Read under the lock, so what's told last is what's so once clients stop coming and going.
        let watching = self.followers.follows(&Followed::Terminal(id.clone()));
        // Told again while it's watched and the hub wants a fresh picture, as after one it couldn't take in, since
        // a new watch begins with one.
        let resync = watching && watch.copy.lock().wants_fresh();
        if *told == Some(watching) && !resync {
            return Ok(());
        }
        if watching {
            watch.copy.lock().asked();
        }
        // Until it answers, since a telling cut short, as one for a client that goes is, may have reached it.
        *told = None;
        match link.call_at_once(worker::TerminalWatch { terminal: id.clone(), watching }).await? {
            Ok(()) => *told = Some(watching),
            Err(e) if e.code == ErrorCode::NotFound => {}
            Err(e) => return Err(e),
        }
        if !watching {
            watch.copy.lock().clear();
        }
        Ok(())
    }

    /// Tells the terminal's worker whether a client watches, on a task of its own, unless a telling is waiting for its
    /// turn already.
    pub(crate) fn terminal_watching_soon(self: &Arc<Self>, id: &TerminalId) {
        // Spawning panics outside a runtime, and nothing stops a watcher being dropped outside one.
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        let Some(watch) = self.terminals.open.lock().get(id).map(|open| open.watch.clone()) else { return };
        if !watch.told.asked() {
            return;
        }
        let (hub, id) = (self.clone(), id.clone());
        runtime.spawn(async move {
            if let Err(e) = hub.terminal_watching(&id).await {
                warn!(
                    name: "terminal.watching_untold",
                    terminal = %id,
                    error = e.message,
                    "Couldn't tell a worker whether a client watches"
                );
            }
        });
    }

    pub(crate) fn terminal_picture(self: &Arc<Self>, link: &WorkerLink, id: &TerminalId, picture: TerminalPicture) {
        let Some(watch) =
            self.terminals.open.lock().get(id).filter(|open| open.on(link.id)).map(|open| open.watch.clone())
        else {
            return;
        };
        if watch.copy.lock().take(picture).is_err() {
            warn!(
                name: "terminal.picture_lacked_rows",
                terminal = %id,
                "A picture lacked rows the hub didn't have, so its worker is asked to begin again"
            );
            self.terminal_watching_soon(id);
        }
    }
}
