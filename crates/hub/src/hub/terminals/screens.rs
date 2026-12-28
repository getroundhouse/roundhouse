//! A terminal's worker sends the hub its screen only while a client follows it.

use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::ApiError;
use protocol::model::TerminalId;
use protocol::terminal::{TerminalExit, TerminalPicture};
use protocol::worker::terminals::{ScreenChange, TerminalsClient};
use rrpc::{Admission, Update};
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::task::AbortHandle;
use tracing::{Instrument as _, warn};

use super::calls::not_open;
use super::copy::{Copy, Incomplete, Kept, Watched};
use crate::hub::{Followed, Hub};
use crate::worker_link::{WorkerLink, failed};

#[derive(Default)]
pub(super) struct Watch(Mutex<Showing>);

#[derive(Default)]
struct Showing {
    copy: Copy,
    reader: Option<Reader>,
    /// Numbers each reader, so one that's been stopped changes nothing after.
    readers: u64,
    /// Told once the reader has what the terminal showed last.
    exit: Option<TerminalExit>,
}

struct Reader {
    number: u64,
    task: AbortHandle,
}

impl Showing {
    fn stop(&mut self) {
        if let Some(reader) = self.reader.take() {
            reader.task.abort();
        }
    }

    fn read_by(&self, number: u64) -> bool {
        self.reader.as_ref().is_some_and(|reader| reader.number == number)
    }

    fn tell_exit(&mut self) {
        if let Some(exit) = self.exit.filter(|_| self.reader.is_none()) {
            self.copy.exited(exit);
        }
    }
}

impl Watch {
    pub(super) fn exited(&self, exit: TerminalExit) {
        let mut showing = self.0.lock();
        showing.exit = Some(exit);
        showing.tell_exit();
    }

    fn take(&self, number: u64, picture: TerminalPicture) -> Result<(), Incomplete> {
        let mut showing = self.0.lock();
        if showing.read_by(number) { showing.copy.take(picture) } else { Ok(()) }
    }

    fn done(&self, number: u64) {
        let mut showing = self.0.lock();
        if showing.read_by(number) {
            showing.reader = None;
            showing.tell_exit();
        }
    }
}

/// Only its subscription's entry in the hub's list of who follows what counts it as watching.
pub(crate) struct Watcher {
    pub(crate) watched: watch::Receiver<Watched>,
    pub(crate) kept: Arc<Mutex<Kept>>,
}

impl Hub {
    pub(crate) fn terminal_watch(&self, id: &TerminalId) -> Result<Watcher, ApiError> {
        let watch = self.screen_of(id).ok_or_else(|| not_open(id))?;
        let showing = watch.0.lock();
        Ok(Watcher { watched: showing.copy.watched(), kept: showing.copy.kept() })
    }

    /// Reads the terminal's screen while a client follows it.
    pub(crate) fn terminal_watching_soon(self: &Arc<Self>, id: &TerminalId) {
        self.read_screen_if_followed(id, false);
    }

    /// As for a connection just taken up, since the one it was read on may have gone.
    pub(super) fn read_screen_again(self: &Arc<Self>, id: &TerminalId) {
        self.read_screen_if_followed(id, true);
    }

    fn screen_of(&self, id: &TerminalId) -> Option<Arc<Watch>> {
        self.terminals.known.lock().open.get(id).map(|open| open.watch.clone())
    }

    fn read_screen_if_followed(self: &Arc<Self>, id: &TerminalId, again: bool) {
        // Spawning panics outside a runtime, and nothing stops a watcher being dropped outside one.
        let Ok(runtime) = Handle::try_current() else { return };
        let Some(watch) = self.screen_of(id) else { return };
        let mut showing = watch.0.lock();
        // Read under the lock, so what's done last is what's so once clients stop coming and going.
        if !self.followers.follows(&Followed::Terminal(id.clone())) {
            showing.stop();
            showing.copy.clear();
            return;
        }
        if showing.reader.is_some() && !again {
            return;
        }
        showing.stop();
        // While there's none, the last picture stays until its worker's next connection is taken up.
        let Ok((_, link)) = self.open_terminal(id) else { return };
        showing.readers += 1;
        let number = showing.readers;
        let task = runtime.spawn(read(link, id.clone(), watch.clone(), number).in_current_span()).abort_handle();
        showing.reader = Some(Reader { number, task });
    }
}

async fn read(link: Arc<WorkerLink>, id: TerminalId, watch: Arc<Watch>, number: u64) {
    loop {
        match read_until_incomplete(&link, &id, &watch, number).await {
            Ok(Some(Incomplete)) => {
                warn!(name: "terminal.picture_lacked_rows", terminal = %id, "Reading a terminal's screen again, since a picture lacked rows");
            }
            Ok(None) => break,
            Err(e) => {
                if link.is_open() {
                    warn!(name: "terminal.screen_unread", terminal = %id, error = e.message, "Couldn't read a terminal's screen");
                }
                break;
            }
        }
    }
    watch.done(number);
}

/// `None` once the shell has ended.
async fn read_until_incomplete(
    link: &WorkerLink,
    id: &TerminalId,
    watch: &Watch,
    number: u64,
) -> Result<Option<Incomplete>, ApiError> {
    let screen = link.service::<TerminalsClient>()?.screen(id.clone()).watch().await.map_err(failed)?;
    let (first, mut updates) = match screen {
        Admission::Accepted(screen) => screen.into_parts(),
        Admission::Refused(e) => return Err(e),
    };
    let mut next = Update::Replace(first);
    loop {
        let taken = match next {
            Update::Replace(picture) | Update::Value(ScreenChange::Picture(picture)) => watch.take(number, picture),
            Update::Value(ScreenChange::Ended) => return Ok(None),
            Update::Progress => Ok(()),
        };
        if let Err(incomplete) = taken {
            return Ok(Some(incomplete));
        }
        next = updates.next().await.map_err(failed)?;
    }
}
