use std::sync::Arc;

use parking_lot::{MappedMutexGuard, Mutex, MutexGuard};
use protocol::client::related_records::Snapshot;
use protocol::client::transcripts::TranscriptsClient;
use rrpc::{Error, Update};

use super::super::ListWatch;
use super::super::follow::{FollowError, Reach, Shared};
use super::inbox::watch_error;
use super::outline::LiveOutline;
use super::reader::Reader;
use crate::records::HubRecords;
use crate::transcript_log::TranscriptLog;
use crate::{Connection, Result};

type Held = Mutex<Arc<TranscriptLog>>;

pub(super) struct TranscriptSource {
    reader: Reader,
    records: Reach<HubRecords>,
    client: TranscriptsClient,
    current: Option<Related>,
    wake: Option<crate::Scheduled>,
    wanted: bool,
    outline: Option<LiveOutline>,
}

struct Related {
    watch: ListWatch<Snapshot>,
    last: std::sync::Weak<Snapshot>,
}

impl TranscriptSource {
    pub(super) fn new(reader: Reader, records: Reach<HubRecords>, client: TranscriptsClient) -> Self {
        Self { reader, records, client, current: None, outline: None, wake: None, wanted: false }
    }

    // Lists reconnects the shared read. Only the wake task and the window belong to this dial.
    pub(super) fn redial(&mut self) {
        self.reader.stop();
        self.wake = None;
        self.outline = None;
        if let Some(current) = &mut self.current {
            current.last = std::sync::Weak::new();
        }
    }

    pub(super) fn stop(&mut self) {
        self.redial();
        self.current = None;
    }

    pub(super) fn release(&mut self) {
        if self.wanted {
            self.records.change(|records| records.forget_chat(&self.reader.document.chat));
            self.wanted = false;
        }
    }

    pub(super) fn caught_up(&self, held: &Held) -> bool {
        self.current.as_ref().is_some_and(|watch| watch.last.strong_count() != 0)
            && self.outline.as_ref().is_none_or(|watch| watch.received)
            && self.reader.caught_up(held)
    }

    pub(super) fn receive(&mut self, connection: &Connection, shared: &Shared<Arc<TranscriptLog>>) -> Result<bool> {
        let held = &shared.held;
        if self.wake.is_none() {
            self.reader.start(connection)?;
            let current = self.current.get_or_insert_with(|| Related {
                watch: ListWatch::new(self.client.related(self.reader.document.chat.clone())),
                last: std::sync::Weak::new(),
            });
            let changed = current.watch.changed().clone();
            let wake = self.reader.wake.clone();
            let task = connection.ready_application()?.schedule(Box::pin(async move {
                while changed.recv_async().await.is_ok() {
                    let Some(sender) = wake.upgrade() else { break };
                    let _ = sender.try_send(());
                }
            }))?;
            self.wake = Some(task);
            if self.reader.document.child.is_none() {
                self.outline = Some(connection.outline(self.reader.document.chat.clone(), self.reader.wake.clone())?);
            }
        }
        // Wakes coalesce, so drain each watch once. A refusal of the outline alone
        // leaves the transcript usable with prompt facts from its loaded rows.
        let visible = self.reader.receive(connection, held)?;
        self.records(connection)?;
        let outline = match self.outline(held) {
            Err(error) if error.is_unauthorized() || error.is_unsupported() => {
                self.outline = None;
                shared.failed(FollowError::Asked(error));
                false
            }
            other => other?,
        };
        Ok(visible || outline)
    }

    fn records(&mut self, connection: &Connection) -> Result<()> {
        let Some(current) = &mut self.current else { return Ok(()) };
        let mut result = Ok(());
        // Read under the records lock so another window cannot apply an older publication last.
        self.records.change(|records| {
            if !connection.inner.folding.owns(records) {
                return false;
            }
            match current.watch.fresh() {
                Err(error) => result = Err(watch_error(error)),
                Ok(Some(list)) if list.chat_id != self.reader.document.chat => result = Err(Error::Malformed.into()),
                Ok(Some(list)) if !std::ptr::eq(current.last.as_ptr(), Arc::as_ptr(&list)) => {
                    current.last = Arc::downgrade(&list);
                    if !self.wanted {
                        records.want_chat(&list.chat_id);
                        self.wanted = true;
                    }
                    return records.related(&list);
                }
                Ok(_) => {}
            }
            false
        });
        result
    }

    fn outline(&mut self, held: &Held) -> Result<bool> {
        let Some(read) = &mut self.outline else { return Ok(false) };
        match read.take()? {
            Some(Update::Replace(list)) => change(held).replace_outline(list.prompts, list.compactions),
            Some(Update::Value(changes)) => change(held).metadata(changes),
            Some(Update::Progress) | None => return Ok(false),
        }
        Ok(true)
    }
}

fn change(held: &Held) -> MappedMutexGuard<'_, TranscriptLog> {
    MutexGuard::map(held.lock(), Arc::make_mut)
}

impl Drop for TranscriptSource {
    fn drop(&mut self) {
        self.release();
    }
}
