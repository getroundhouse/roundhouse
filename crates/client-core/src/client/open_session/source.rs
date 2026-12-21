use std::sync::Arc;
use std::time::Instant;

use parking_lot::{MappedMutexGuard, Mutex, MutexGuard};
use protocol::client::reader::Item;
use protocol::client::session_records::{ChatRecordsClient, Snapshot, Update as Records};
use protocol::client::transcripts::TranscriptsClient;
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::Seq;
use rrpc::{Error, Update};

use super::super::follow::{FollowError, Reach, Shared};
use super::inbox::{Inbox, Watch};
use super::outline::LiveOutline;
use super::reader::Reader;
use crate::records::HubRecords;
use crate::session_log::SessionLog;
use crate::{Connection, Result};

type Held = Mutex<Arc<SessionLog>>;
type Approvals = Vec<(Seq, Option<Item>)>;

pub(super) struct SessionSource {
    reader: Reader,
    records: Reach<HubRecords>,
    current: Option<Watch<Snapshot, Records>>,
    outline: Option<LiveOutline>,
    approvals: Option<Inbox<Approvals>>,
}

impl SessionSource {
    pub(super) fn new(reader: Reader, records: Reach<HubRecords>) -> Self {
        records.change(|records| {
            records.want_session(&reader.document.chat);
            false
        });
        Self { reader, records, current: None, outline: None, approvals: None }
    }

    pub(super) fn stop(&mut self) {
        self.reader.stop();
        self.current = None;
        self.outline = None;
        self.approvals = None;
    }

    pub(super) fn caught_up(&self, held: &Held) -> bool {
        self.current.as_ref().is_some_and(|watch| watch.received)
            && self.outline.as_ref().is_none_or(|watch| watch.received)
            && self.approvals.is_none()
            && self.reader.caught_up(held)
    }

    pub(super) fn receive(&mut self, connection: &Connection, shared: &Shared<Arc<SessionLog>>) -> Result<bool> {
        let held = &shared.held;
        if self.current.is_none() {
            change(held).reconnected();
            self.reader.start(connection)?;
            let client = connection.application_client().ok_or(Error::Disconnected)?.clone();
            let records = ChatRecordsClient::new(client).current(self.reader.document.chat.clone());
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
        let approvals = self.approvals(connection, held)?;
        Ok(visible || outline || approvals)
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

    fn approvals(&mut self, connection: &Connection, held: &Held) -> Result<bool> {
        if self.reader.document.child.is_some() {
            return Ok(false);
        }
        let mut fetched = false;
        if let Some(read) = &mut self.approvals {
            let Some(items) = read.take()? else { return Ok(false) };
            self.approvals = None;
            let mut log = change(held);
            for (seq, item) in items {
                log.install_request(seq, item);
            }
            fetched = true;
        }
        if !held.lock().has_requests() {
            return Ok(fetched);
        }
        let requests = change(held).requests_to_fetch();
        if !requests.is_empty() {
            let chat = self.reader.document.chat.clone();
            let client = TranscriptsClient::new(connection.application_client().ok_or(Error::Disconnected)?.clone());
            let read = Inbox::start(connection, self.reader.wake.clone(), |out| async move {
                let mut items = Vec::with_capacity(requests.len());
                for seq in requests {
                    let item = client.approval(chat.clone(), seq).until(Instant::now() + RPC_TIMEOUT).await?;
                    items.push((seq, item));
                }
                out.send(Ok(items)).await
            })?;
            self.approvals = Some(read);
        }
        Ok(fetched)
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
