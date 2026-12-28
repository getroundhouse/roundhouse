use std::sync::Arc;

use parking_lot::{MappedMutexGuard, Mutex, MutexGuard};
use protocol::client::session_records::{ChatRecordsClient, Snapshot, Update as Records};
use rrpc::{Error, Update};

use super::super::follow::{FollowError, Reach, Shared};
use super::inbox::Watch;
use super::outline::LiveOutline;
use super::reader::Reader;
use crate::records::HubRecords;
use crate::session_log::SessionLog;
use crate::{Connection, Result};

type Held = Mutex<Arc<SessionLog>>;

pub(super) struct SessionSource {
    reader: Reader,
    records: Reach<HubRecords>,
    current: Option<Watch<Snapshot, Records>>,
    outline: Option<LiveOutline>,
}

impl SessionSource {
    pub(super) fn new(reader: Reader, records: Reach<HubRecords>) -> Self {
        records.change(|records| {
            records.want_session(&reader.document.chat);
            false
        });
        Self { reader, records, current: None, outline: None }
    }

    pub(super) fn stop(&mut self) {
        self.reader.stop();
        self.current = None;
        self.outline = None;
    }

    pub(super) fn caught_up(&self, held: &Held) -> bool {
        self.current.as_ref().is_some_and(|watch| watch.received)
            && self.outline.as_ref().is_none_or(|watch| watch.received)
            && self.reader.caught_up(held)
    }

    pub(super) fn receive(&mut self, connection: &Connection, shared: &Shared<Arc<SessionLog>>) -> Result<bool> {
        let held = &shared.held;
        if self.current.is_none() {
            self.reader.start(connection)?;
            let client = connection.application_client::<ChatRecordsClient>().ok_or(Error::Disconnected)?;
            let records = client.current(self.reader.document.chat.clone());
            self.current = Some(Watch::watch(connection, self.reader.wake.clone(), records)?);
            if self.reader.document.child.is_none() {
                self.outline = Some(connection.outline(self.reader.document.chat.clone(), self.reader.wake.clone())?);
            }
        }
        // Wakes coalesce, so drain each watch once. A refusal of the outline alone
        // leaves the transcript usable with prompt facts from its loaded rows.
        let visible = self.reader.receive(connection, held)?;
        self.records()?;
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

    fn records(&mut self) -> Result<()> {
        let Some(current) = &mut self.current else { return Ok(()) };
        let Some((item, through)) = current.take()? else { return Ok(()) };
        match item {
            Update::Replace(list) | Update::Value(Records::Replace(list)) => {
                if list.session_id != self.reader.document.chat || list.rev.get() != through {
                    return Err(Error::Malformed.into());
                }
                self.records.change(|records| records.apply_session_list(list.into()));
            }
            Update::Value(Records::Changed(change)) => {
                if change.rev().get() != through {
                    return Err(Error::Malformed.into());
                }
                self.records.change(|records| records.apply_notice(change.into()));
            }
            Update::Progress => {}
        }
        Ok(())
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

fn change(held: &Held) -> MappedMutexGuard<'_, SessionLog> {
    MutexGuard::map(held.lock(), Arc::make_mut)
}

impl Drop for SessionSource {
    fn drop(&mut self) {
        self.records.change(|records| records.forget_session(&self.reader.document.chat));
    }
}
