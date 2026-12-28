use protocol::capability::approvals::{Decision, Request};
use protocol::event::EventBody;
use protocol::model::ApprovalId;

use super::super::approvals::open_on;
use super::super::events::insert_scheduled;
use super::super::follows::asked_on;
use super::super::{Store, StoreError};
use super::Schedule;
use crate::scheduling::Hold;

impl Store {
    /// Returns false without recording anything if the chat or its workspace has closed.
    pub(crate) fn open_hub_request(
        &self,
        chat: &mut Schedule,
        id: &ApprovalId,
        about: protocol::event::About,
        request: Request,
    ) -> Result<bool, StoreError> {
        chat.change(self, |tx, session, now, saved| {
            match saved.hold {
                Some(Hold::ChatClosed | Hold::EndingForArchive | Hold::WorkspaceUnavailable | Hold::Unknown) => {
                    return Ok(false);
                }
                Some(Hold::SetupRunning) | None => {}
            }
            let body = EventBody::ApprovalRequested {
                approval_id: id.clone(),
                request: Box::new(request),
                about,
                asked_by: None,
            };
            insert_scheduled(tx, session, now, None, &body, None)?;
            tx.told(asked_on(tx, session, now, &body)?);
            Ok::<_, StoreError>(true)
        })
    }

    /// No decision means nobody can answer it any more. Returns false if it was closed already, such as by Stop.
    pub(crate) fn close_hub_request(
        &self,
        chat: &mut Schedule,
        id: &ApprovalId,
        decision: Option<Decision>,
    ) -> Result<bool, StoreError> {
        chat.change(self, |tx, session, now, _| resolve(tx, session, now, id, decision))
    }

    pub(crate) fn answer_hub_request_until(
        &self,
        chat: &mut Schedule,
        id: &ApprovalId,
        decision: Decision,
        deadline: std::time::Instant,
        authorize: impl FnOnce() -> rrpc::Result<()>,
    ) -> Result<rrpc::Result<bool>, StoreError> {
        self.with_writer_until(deadline, authorize, |writer| {
            chat.change_on(self, writer, |tx, session, now, _| resolve(tx, session, now, id, Some(decision)))
        })
    }

    /// Only the hub that asked can act on the answer, so an earlier hub's requests can't be answered.
    pub(crate) fn cancel_hub_requests(&self, chat: &mut Schedule) -> Result<(), StoreError> {
        for id in self.open_approvals(&chat.id)?.iter().filter(|id| id.is_the_hubs()) {
            self.close_hub_request(chat, id, None)?;
        }
        Ok(())
    }
}

fn resolve(
    tx: &super::Commit<'_>,
    session: &protocol::model::SessionId,
    now: i64,
    id: &ApprovalId,
    decision: Option<Decision>,
) -> Result<bool, StoreError> {
    if !open_on(tx, session)?.iter().any(|open| open.approval_id == *id) {
        return Ok(false);
    }
    let body =
        EventBody::ApprovalResolved { approval_id: id.clone(), decision: decision.map(Box::new), by_setting: false };
    insert_scheduled(tx, session, now, None, &body, None)?;
    Ok(true)
}
