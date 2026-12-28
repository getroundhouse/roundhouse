use protocol::capability::approvals::{Decision, Request};
use protocol::event::{ApprovalChange, EventBody};
use protocol::model::{ApprovalId, OpenApproval, RunId, Seq, SessionId};
use rusqlite::{Connection, OptionalExtension, params};

use super::super::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock, required_json_at, seq_of};

columns! { struct Entry { seq, run, body } }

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
        "UPDATE chats SET open_approvals = ? WHERE id = ?",
        params![serde_json::to_string(&open)?, id.as_str()],
    )?;
    Ok(Some(open))
}

/// Oldest first.
fn open_on(conn: &Connection, id: &SessionId) -> Result<Vec<OpenApproval>, StoreError> {
    let json: String =
        conn.query_row("SELECT open_approvals FROM chats WHERE id = ?", [id.as_str()], OneValue::read)?;
    Ok(serde_json::from_str(&json)?)
}

impl Store {
    pub(crate) fn sessions_with_approvals(&self) -> Result<Vec<SessionId>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare("SELECT id FROM chats WHERE open_approvals <> '[]'")?;
        let ids = statement.query_map([], OneValue::read::<String>)?;
        Ok(ids.map(|id| id.map(SessionId::from)).collect::<rusqlite::Result<_>>()?)
    }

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
    pub fn approval_request(&self, session: &SessionId, approval: &ApprovalId) -> Result<Option<Request>, StoreError> {
        request_on(&lock(&self.reader), session, approval)
    }

    /// Whether a person answered it, rather than it being withdrawn or still waiting.
    pub(crate) fn approval_was_decided(&self, session: &SessionId, approval: &ApprovalId) -> Result<bool, StoreError> {
        was_decided(&lock(&self.reader), session, approval)
    }

    /// Only the latest request can still be waiting. Its answer must follow it, even if another run
    /// used the same ID, and predate the events just released on this connection.
    pub fn recorded_answer(
        &self,
        session: &SessionId,
        approval: &ApprovalId,
        run: RunId,
        through: Seq,
    ) -> Result<Option<(EventBody, Decision)>, StoreError> {
        let conn = lock(&self.reader);
        let entry = Entry::at(0);
        let mut statement = conn.prepare(&format!(
            "SELECT {} FROM events WHERE session_id = ? AND kind IN ('approval_requested', 'approval_resolved')
             AND json_extract(body, '$.approval_id') = ? ORDER BY seq DESC LIMIT 2",
            Entry::LIST
        ))?;
        let mut rows = statement.query(params![session.as_str(), approval.as_str()])?;
        let Some(answer) = rows.next()? else { return Ok(None) };
        if seq_of(answer, entry.seq)? > through {
            return Ok(None);
        }
        let EventBody::ApprovalResolved { decision: Some(decision), .. } = required_json_at(answer, entry.body)? else {
            return Ok(None);
        };
        let Some(request) = rows.next()? else { return Ok(None) };
        if request.at::<Option<i64>>(entry.run)? != Some(run.get().cast_signed()) {
            return Ok(None);
        }
        Ok(Some((required_json_at(request, entry.body)?, *decision)))
    }
}
