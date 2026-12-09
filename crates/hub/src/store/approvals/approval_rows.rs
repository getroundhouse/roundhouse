use protocol::capability::approvals::{Decision, Request};
use protocol::event::{ApprovalChange, EventBody};
use protocol::model::{ApprovalId, OpenApproval, Seq, SessionId};
use rusqlite::{Connection, OptionalExtension, params};

use super::super::{OneValue, Store, StoreError, lock};

/// Notes how `body` changes the session's open approvals, in the transaction that records it, and returns them if it
/// changed them. A request for one that's open already changes nothing, nor does resolving one that isn't.
pub(in super::super) fn note_approvals(
    conn: &Connection,
    id: &SessionId,
    seq: Seq,
    body: &EventBody,
) -> Result<Option<Vec<OpenApproval>>, StoreError> {
    let Some(change) = body.approval_change() else { return Ok(None) };
    let approval_id = change.approval_id();
    let mut open = open_on(conn, id)?;
    let was_open = open.iter().any(|approval| approval.approval_id == *approval_id);
    let requested = match change {
        ApprovalChange::Opens { .. } => true,
        ApprovalChange::Closes(_) => false,
    };
    if requested == was_open {
        return Ok(None);
    }
    if requested {
        open.push(OpenApproval { seq, approval_id: approval_id.clone() });
    } else {
        open.retain(|approval| approval.approval_id != *approval_id);
    }
    conn.execute(
        "UPDATE sessions SET open_approvals = ? WHERE id = ?",
        params![serde_json::to_string(&open)?, id.as_str()],
    )?;
    Ok(Some(open))
}

/// Oldest first.
fn open_on(conn: &Connection, id: &SessionId) -> Result<Vec<OpenApproval>, StoreError> {
    let json: String =
        conn.query_row("SELECT open_approvals FROM sessions WHERE id = ?", [id.as_str()], OneValue::read)?;
    Ok(serde_json::from_str(&json)?)
}

impl Store {
    /// Oldest first.
    pub fn open_approvals(&self, session_id: &SessionId) -> Result<Vec<ApprovalId>, StoreError> {
        let open = open_on(&lock(&self.reader), session_id)?;
        Ok(open.into_iter().map(|approval| approval.approval_id).collect())
    }
}

pub(in crate::store) const REQUEST: &str = "SELECT body FROM events \
     WHERE session_id = ? AND kind = 'approval_requested' AND json_extract(body, '$.approval_id') = ? \
     ORDER BY seq DESC LIMIT 1";

/// Including one just answered, whose decision still has to reach its agent.
pub(in super::super) fn request_on(
    conn: &Connection,
    session: &SessionId,
    approval: &ApprovalId,
) -> Result<Option<Request>, StoreError> {
    let params = params![session.as_str(), approval.as_str()];
    let body: Option<String> = conn.query_row(REQUEST, params, OneValue::read).optional()?;
    let Some(body) = body else { return Ok(None) };
    let EventBody::ApprovalRequested { request, .. } = serde_json::from_str(&body)? else { return Ok(None) };
    Ok(Some(*request))
}

impl Store {
    pub fn approval_request(&self, session: &SessionId, approval: &ApprovalId) -> Result<Option<Request>, StoreError> {
        request_on(&lock(&self.reader), session, approval)
    }
}

/// Recorded without what was typed in answer to a secret question.
const RESOLUTION: &str = "SELECT body FROM events \
     WHERE session_id = ? AND kind = 'approval_resolved' AND json_extract(body, '$.approval_id') = ? \
     ORDER BY seq DESC LIMIT 1";

impl Store {
    /// `Some(None)` where it was cancelled. A decision comes back without what was typed in answer to a secret
    /// question.
    pub fn approval_decision(
        &self,
        session: &SessionId,
        approval: &ApprovalId,
    ) -> Result<Option<Option<Decision>>, StoreError> {
        let params = params![session.as_str(), approval.as_str()];
        let body: Option<String> = lock(&self.reader).query_row(RESOLUTION, params, OneValue::read).optional()?;
        let Some(body) = body else { return Ok(None) };
        let EventBody::ApprovalResolved { decision, .. } = serde_json::from_str(&body)? else { return Ok(None) };
        Ok(Some(decision.map(|decision| *decision)))
    }

    pub fn approval_asked(&self, session: &SessionId, approval: &ApprovalId) -> Result<Option<EventBody>, StoreError> {
        let params = params![session.as_str(), approval.as_str()];
        let body: Option<String> = lock(&self.reader).query_row(REQUEST, params, OneValue::read).optional()?;
        body.map(|body| serde_json::from_str(&body)).transpose().map_err(StoreError::from)
    }
}
