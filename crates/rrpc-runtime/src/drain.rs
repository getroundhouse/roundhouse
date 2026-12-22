use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use rrpc_core::{Error, Kind, Result};
use tokio::sync::watch;

// Each attempt owns a receiver. Once admission to a batch ends, the last receiver's
// drop completes every wait, even if the task was cancelled or some waits were dropped.
type Batch = watch::Sender<()>;
pub(crate) type CommandTicket = watch::Receiver<()>;

async fn wait(batches: impl IntoIterator<Item = Batch>) {
    for batch in batches {
        batch.closed().await;
    }
}

#[derive(Default)]
pub(crate) struct Outgoing {
    current: HashMap<&'static str, Batch>,
    earlier: Vec<(&'static str, Batch)>,
}

impl Outgoing {
    pub(crate) fn admit(&mut self, method: &'static str) -> CommandTicket {
        self.current.entry(method).or_default().subscribe()
    }

    pub(crate) fn snapshot(&mut self, excluded: &[&str]) -> impl Future<Output = ()> + Send + use<> {
        // Overlapping waits must still see earlier attempts, including ones a previous wait skipped.
        self.earlier.extend(self.current.drain());
        self.earlier.retain(|(_, batch)| !batch.is_closed());
        let batches = self.earlier.iter().filter(|(name, _)| !excluded.contains(name)).map(|(_, batch)| batch.clone());
        wait(batches.collect::<Vec<_>>())
    }
}

/// Share across the connections whose incoming commands must finish together.
#[derive(Clone, Default)]
pub struct ServerDrain(Arc<Mutex<Admission>>);

#[derive(Default)]
struct Admission {
    closed: bool,
    commands: Batch,
}

impl ServerDrain {
    /// Permanently refuse new requests now. Wait for exchanges that admitted a command and for their handlers.
    /// Repeated calls wait for the same work. Dropping the wait leaves the work running.
    pub fn begin_shutdown(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut admission = self.0.lock();
        admission.closed = true;
        wait([admission.commands.clone()])
    }

    pub(crate) fn admit(&self, kind: Kind, ticket: &mut Option<CommandTicket>) -> Result<()> {
        let admission = self.0.lock();
        if admission.closed {
            return Err(Error::Overloaded);
        }
        if kind == Kind::Command {
            ticket.get_or_insert_with(|| admission.commands.subscribe());
        }
        Ok(())
    }
}
