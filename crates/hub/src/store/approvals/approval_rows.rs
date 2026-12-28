use protocol::capability::approvals::Request;
use protocol::event::{ApprovalChange, EventBody};
use protocol::model::{ApprovalId, OpenApproval, RunId, Seq, SessionId};
use rusqlite::{Connection, OptionalExtension, params};

use super::super::{OneValue, Store, StoreError, lock, seq_column};

/// Notes how `body` changes the session's open approvals, in the transaction that records it. A request for one that's
/// open already changes nothing, nor does resolving one that isn't.
pub(in super::super) fn note_approvals(
    conn: &Connection,
    id: &SessionId,
    seq: Seq,
    body: &EventBody,
) -> Result<(), StoreError> {
    let Some(change) = body.approval_change() else { return Ok(()) };
    let approval_id = change.approval_id();
    let mut open = open_on(conn, id)?;
    let was_open = open.iter().any(|approval| approval.approval_id == *approval_id);
    let requested = match change {
        ApprovalChange::Opens { .. } => true,
        ApprovalChange::Closes(_) => false,
    };
    if requested == was_open {
        return Ok(());
    }
    if requested {
        open.push(OpenApproval { seq, approval_id: approval_id.clone() });
    } else {
        open.retain(|approval| approval.approval_id != *approval_id);
    }
    conn.execute(
        "UPDATE chats SET open_approvals = ? WHERE id = ?",
        params![serde_json::to_string(&open)?, id.as_str()],
    )?;
    Ok(())
}

/// Oldest first.
pub(in super::super) fn open_on(conn: &Connection, id: &SessionId) -> Result<Vec<OpenApproval>, StoreError> {
    let json: String =
        conn.query_row("SELECT open_approvals FROM chats WHERE id = ?", [id.as_str()], OneValue::read)?;
    Ok(serde_json::from_str(&json)?)
}

/// Those `run` asked for, and any no run did, or all of them if it's `None`. Oldest first.
pub(in super::super) fn asked_by_on(
    conn: &Connection,
    id: &SessionId,
    run: Option<RunId>,
) -> Result<Vec<ApprovalId>, StoreError> {
    let mut asked = conn.prepare_cached("SELECT run FROM events WHERE session_id = ? AND seq = ?")?;
    let mut open = Vec::new();
    for approval in open_on(conn, id)? {
        let params = params![id.as_str(), seq_column(approval.seq)];
        let by: Option<i64> = asked.query_row(params, OneValue::read).optional()?.flatten();
        if run.is_none_or(|run| by.is_none_or(|by| by == run.get().cast_signed())) {
            open.push(approval.approval_id);
        }
    }
    Ok(open)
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

/// As the log has it last.
pub(in super::super) fn asked_for_on(
    conn: &Connection,
    session: &SessionId,
    approval: &ApprovalId,
) -> Result<Option<EventBody>, StoreError> {
    let params = params![session.as_str(), approval.as_str()];
    let body: Option<String> = conn.query_row(REQUEST, params, OneValue::read).optional()?;
    Ok(body.map(|body| serde_json::from_str(&body)).transpose()?)
}

pub(in super::super) fn request_on(
    conn: &Connection,
    session: &SessionId,
    approval: &ApprovalId,
) -> Result<Option<Request>, StoreError> {
    let asked = asked_for_on(conn, session, approval)?;
    let Some(EventBody::ApprovalRequested { request, .. }) = asked else { return Ok(None) };
    Ok(Some(*request))
}

pub(in crate::store) fn was_decided(
    conn: &Connection,
    session: &SessionId,
    approval: &ApprovalId,
) -> Result<bool, StoreError> {
    let answered = "SELECT 1 FROM events WHERE session_id = ? AND kind = 'approval_resolved'
         AND json_extract(body, '$.approval_id') = ? AND json_extract(body, '$.decision') IS NOT NULL";
    Ok(conn.prepare_cached(answered)?.exists(params![session.as_str(), approval.as_str()])?)
}

impl Store {
    /// Whether a person answered it, rather than it being withdrawn or still waiting.
    pub(crate) fn approval_was_decided(&self, session: &SessionId, approval: &ApprovalId) -> Result<bool, StoreError> {
        was_decided(&lock(&self.reader), session, approval)
    }
}
