use protocol::capability::approvals::{Decision, Request};
use protocol::event::EventBody;
use protocol::model::ApprovalId;
use protocol::worker::executions::TurnId;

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
        turn: TurnId,
        id: &ApprovalId,
        about: protocol::event::About,
        request: Request,
    ) -> Result<bool, StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            if !saved.admits(turn) {
                return Ok(false);
            }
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
            insert_scheduled(tx, chat, now, None, &body, None)?;
            tx.told(asked_on(tx, chat, now, &body)?);
            Ok::<_, StoreError>(true)
        })
    }

    /// No decision means nobody can answer it any more. Returns false if it was closed already, such as by Stop.
    pub(crate) fn close_hub_request(
        &self,
        chat: &mut Schedule,
        id: &ApprovalId,
        answer: Option<(TurnId, Decision)>,
    ) -> Result<bool, StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            let decision = match answer {
                Some((turn, decision)) if saved.admits(turn) => Some(decision),
                Some(_) => return Ok(false),
                None => None,
            };
            resolve(tx, chat, now, id, decision)
        })
    }

    pub(crate) fn answer_hub_request_until(
        &self,
        chat: &mut Schedule,
        id: &ApprovalId,
        (turn, decision): (TurnId, Decision),
        deadline: std::time::Instant,
        authorize: impl FnOnce() -> rrpc::Result<()>,
    ) -> Result<rrpc::Result<bool>, StoreError> {
        self.with_writer_until(deadline, authorize, |writer| {
            chat.change_on(self, writer, |tx, chat, now, saved| {
                if !saved.admits(turn) {
                    return Ok(false);
                }
                resolve(tx, chat, now, id, Some(decision))
            })
        })
    }

    /// Only the hub that asked can act on the answer, so an earlier hub's requests can't be answered.
    pub(crate) fn cancel_hub_requests(&self, chat: &mut Schedule) -> Result<(), StoreError> {
        if chat.read(self)?.undecided.iter().any(ApprovalId::is_the_hubs) {
            chat.change(self, |tx, chat, now, saved| expire(tx, chat, now, &saved.undecided))?;
        }
        Ok(())
    }
}

pub(super) fn expire(
    tx: &super::Commit<'_>,
    chat: &protocol::model::ChatId,
    now: i64,
    open: &[ApprovalId],
) -> Result<(), StoreError> {
    for id in open.iter().filter(|id| id.is_the_hubs()) {
        // An exit can already have closed this request in the same commit.
        resolve(tx, chat, now, id, None)?;
    }
    Ok(())
}

fn resolve(
    tx: &super::Commit<'_>,
    chat: &protocol::model::ChatId,
    now: i64,
    id: &ApprovalId,
    decision: Option<Decision>,
) -> Result<bool, StoreError> {
    if !open_on(tx, chat)?.iter().any(|open| open.approval_id == *id) {
        return Ok(false);
    }
    let body =
        EventBody::ApprovalResolved { approval_id: id.clone(), decision: decision.map(Box::new), by_setting: false };
    insert_scheduled(tx, chat, now, None, &body, None)?;
    Ok(true)
}
