use std::sync::Arc;

use parking_lot::{MappedMutexGuard, Mutex, MutexGuard};
use protocol::client::listed::Listed;
use protocol::client::log;
use protocol::client::subscriptions::{LogFrom, Subject};
use protocol::event::SessionEvent;
use protocol::model::{Place, SessionId, SubagentId};

use super::super::follow::{Reach, Source};
use super::super::{Connection, Result, Subscription, SubscriptionItem};
use super::View;
use crate::records::HubRecords;
use crate::session_log::{Position, SessionLog};

pub(super) struct SessionSource {
    pub(super) session_id: SessionId,
    pub(super) view: View,
    /// Whether the hub has said how far the events go, on this connection.
    pub(super) placed: bool,
    /// Goes at client protocol 7. Resuming by place needs a build check until `Transcripts.follow` replaces the rows.
    pub(super) read_from: Option<String>,
    pub(super) records: Reach<HubRecords>,
}

impl SessionSource {
    pub(super) fn subagent(&self) -> Option<&SubagentId> {
        self.view.subagent()
    }

    /// A hub of another build may have migrated the events, which catching up from one past the last would miss. Builds
    /// no install or package stamped all say the same, so the log isn't read again between two of them.
    fn read_again_on_another_build(&mut self, connection: &Connection, held: &Mutex<Arc<SessionLog>>) {
        let build = connection.hub_version();
        match &self.read_from {
            Some(read_from) if read_from == build => {}
            Some(_) => {
                self.read_from = Some(build.to_string());
                change(held).read_again();
            }
            None => self.read_from = Some(build.to_string()),
        }
    }

    pub(super) fn place(&mut self, connection: &Connection, held: &Mutex<Arc<SessionLog>>) -> Result<()> {
        if self.placed {
            return Ok(());
        }
        let (_, last) = connection.session_read_places(&self.session_id, self.subagent(), Place::new(1), 1)?;
        change(held).reaches(last);
        self.placed = true;
        Ok(())
    }
}

impl Source for SessionSource {
    type Held = Arc<SessionLog>;

    fn reconnected(&mut self) {
        self.placed = false;
    }

    fn resume(&mut self, connection: &Connection, held: &Mutex<Arc<SessionLog>>) -> Result<Subscription> {
        self.place(connection, held)?;
        self.read_again_on_another_build(connection, held);
        // Events arrive in order with no gaps, so carrying on from one past the last misses nothing, whatever
        // was fetched meanwhile.
        let place = held.lock().received().next().place();
        let from = LogFrom::Place { subagent: self.subagent().cloned(), place };
        let subscription = connection.follow(Subject::Session { id: self.session_id.clone(), from: Some(from) })?;
        change(held).retry_failed();
        Ok(subscription)
    }

    fn apply(&mut self, _: &Connection, held: &Mutex<Arc<SessionLog>>, item: SubscriptionItem) -> Result<bool> {
        let records = |change: &dyn Fn(&mut HubRecords) -> bool| {
            self.records.change(change);
        };
        let mut log = change(held);
        Ok(match item {
            SubscriptionItem::Listed(listed) => {
                if let Listed::Session(listed) = *listed {
                    records(&|records| records.apply_session_list(listed.clone()));
                }
                false
            }
            SubscriptionItem::Notice(notice) => {
                records(&|records| records.apply_notice((*notice).clone()));
                false
            }
            SubscriptionItem::Event(event) => {
                log.apply_event(*event);
                true
            }
            SubscriptionItem::Tail(tail) => {
                log.apply_tail(tail);
                true
            }
            SubscriptionItem::Delta(delta) => {
                log.apply_delta(&delta);
                true
            }
            SubscriptionItem::Terminal(_) | SubscriptionItem::TerminalPicture(_) => false,
        })
    }

    fn asked(
        &mut self,
        connection: Option<&Connection>,
        held: &Mutex<Arc<SessionLog>>,
        tell: &dyn Fn(),
    ) -> Result<bool> {
        let Some(connection) = connection else { return Ok(false) };
        let pages = change(held).pages_to_fetch();
        let requests = change(held).requests_to_fetch();
        let fetched = !pages.is_empty() || !requests.is_empty();
        for range in pages {
            let start = range.start;
            match read_range(connection, &self.session_id, &self.view, range) {
                Ok(events) => {
                    change(held).install_page(start, events);
                    tell();
                }
                Err(e) => {
                    change(held).fetch_failed();
                    return Err(e);
                }
            }
        }
        // By its `seq`, from the whole log, whichever events this view holds.
        for seq in requests {
            match connection.session_read(&self.session_id, seq, 1, false) {
                Ok((events, _)) => change(held).install_request(seq, events.into_iter().next()),
                Err(e) => {
                    change(held).fetch_failed();
                    return Err(e);
                }
            }
        }
        let listed = self.subagent().is_none() && self.list_outline(connection, held)?;
        Ok(listed || fetched)
    }
}

impl SessionSource {
    /// Once subscribed, one log prefix covers both kinds of line. Live events that overlap
    /// the snapshot join by sequence, including settlements of prompts outside the loaded pages.
    fn list_outline(&self, connection: &Connection, held: &Mutex<Arc<SessionLog>>) -> Result<bool> {
        let (prompts, compactions) = {
            let log = held.lock();
            (log.wants_prompt_list(), log.wants_compaction_list())
        };
        if !prompts && !compactions {
            return Ok(false);
        }
        let id = &self.session_id;
        if connection.application_client().is_some() {
            let outline = connection.outline(id).inspect_err(|_| {
                let mut log = change(held);
                log.prompt_list_failed();
                log.compaction_list_failed();
            })?;
            let mut log = change(held);
            log.list_prompts(outline.prompts);
            log.list_compactions(outline.compactions);
        } else {
            // Goes at client protocol 7. Six can finish one list and retry only the other.
            if prompts {
                let lines = connection
                    .call(log::SessionPromptList { id: id.clone() })
                    .inspect_err(|_| change(held).prompt_list_failed())?;
                change(held).list_prompts(lines.prompts);
            }
            if compactions {
                let lines = connection
                    .call(log::SessionCompactionList { id: id.clone() })
                    .inspect_err(|_| change(held).compaction_list_failed())?;
                change(held).list_compactions(lines.compactions);
            }
        }
        Ok(true)
    }
}

/// The log, to change. A version a reader holds stays as it was, and the next one has the change.
fn change(held: &Mutex<Arc<SessionLog>>) -> MappedMutexGuard<'_, SessionLog> {
    MutexGuard::map(held.lock(), Arc::make_mut)
}

/// The events of `view` at these positions. A size limit can cut a read short, so this keeps going until the range is
/// complete.
pub(super) fn read_range(
    connection: &Connection,
    session_id: &SessionId,
    view: &View,
    range: std::ops::Range<Position>,
) -> Result<Vec<SessionEvent>> {
    let mut events = Vec::new();
    let mut from = range.start;
    while from < range.end {
        // As many as there are rows from here to the end. 0, where no event is, has no row, so it adds none.
        let rows = from.row().unwrap_or(0)..range.end.row().unwrap_or(0);
        let limit = u32::try_from(rows.len()).unwrap_or(u32::MAX);
        let page = connection.session_read_places(session_id, view.subagent(), from.place(), limit)?.0;
        let Some(last) = page.last().map(Position::of) else { break };
        events.extend(page);
        from = last.next();
    }
    Ok(events)
}

/// The session's own records reach a client only while it follows the session, so they go once nothing follows it.
impl Drop for SessionSource {
    fn drop(&mut self) {
        self.records.change(|records| records.forget_session(&self.session_id));
    }
}
