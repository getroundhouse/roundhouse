use hub_transcript::{Occurrence, Role};
use protocol::capability::approvals::Decision;
use protocol::event::EventBody;
use protocol::model::{ApprovalId, CommandId, Seq, SubagentId, ToolUseId};
use rusqlite::{OptionalExtension, params};

use super::recording::{Index, name};
use crate::store::{OneValue, StoreError, json_at, seq_column, seq_of};

const BY_ID: &str = "SELECT seq FROM events INDEXED BY approval_by_id
    WHERE session_id=? AND kind='approval_requested'
    AND CASE WHEN json_valid(body) THEN json_extract(body,'$.approval_id') END=? AND seq<? LIMIT 2";
const BY_CALL: &str = "SELECT seq FROM events INDEXED BY approval_by_call
    WHERE session_id=? AND kind='approval_requested'
    AND CASE WHEN json_valid(body) THEN json_extract(body,'$.tool_use_id') END=? AND seq<? LIMIT 2";

impl Index<'_> {
    pub(super) fn settle(&self, seq: Seq, kind: &str, role: Role) -> Result<(), StoreError> {
        let owner = Occurrence { seq, member: 0 };
        if seq < self.source.seq
            && self
                .db
                .prepare_cached("SELECT 1 FROM events WHERE session_id=? AND seq=? AND kind=? AND subagent IS NULL")?
                .exists(params![self.session, seq_column(seq), kind])?
            && !self.has(owner, role)?
        {
            self.link(Some(owner), role, None, None)?;
        }
        Ok(())
    }

    pub(super) fn answer(&self, asked: Seq, question: &ApprovalId) -> Result<(), StoreError> {
        if asked < self.source.seq
            && self
                .db
                .prepare_cached(
                    "SELECT 1 FROM events WHERE session_id=? AND seq=? AND kind='question_asked'
                    AND CASE WHEN json_valid(body) THEN json_extract(body,'$.question_id') END=?",
                )?
                .exists(params![self.session, seq_column(asked), question.as_str()])?
        {
            self.link(Some(Occurrence { seq: asked, member: 0 }), Role::Answer, None, None)?;
        }
        Ok(())
    }

    fn request(&self, sql: &str, id: &str) -> Result<Option<Occurrence>, StoreError> {
        if id.is_empty() {
            return Ok(None);
        }
        let mut query = self.db.prepare_cached(sql)?;
        let mut rows = query.query(params![self.session, id, seq_column(self.source.seq)])?;
        let Some(row) = rows.next()? else { return Ok(None) };
        let seq = seq_of(row, OneValue)?;
        Ok(rows.next()?.is_none().then_some(Occurrence { seq, member: 0 }))
    }

    pub(super) fn command(&self, id: &CommandId) -> Result<(), StoreError> {
        let Some(asked) = self.request(crate::store::events::commands::BY_ID, id.as_str())? else { return Ok(()) };
        self.link(Some(asked), Role::Command, None, None)
    }

    pub(super) fn resolution(&self, id: &ApprovalId) -> Result<(), StoreError> {
        let Some(request) = self.request(BY_ID, id.as_str())? else { return Ok(()) };
        if self.has(request, Role::Resolution)? {
            return Ok(());
        }
        self.link(Some(request), Role::Resolution, None, None)?;
        // Either row can be the only one in the window.
        Index { source: request, ..*self }.link(Some(self.source), Role::Request, None, None)
    }

    pub(super) fn denial(&self, id: &ToolUseId, document: Option<&SubagentId>) -> Result<(), StoreError> {
        let Some(request) = self.request(BY_CALL, id.as_str())? else { return Ok(()) };
        let resolution = self
            .db
            .prepare_cached(
                "SELECT seq FROM transcript_sources WHERE session_id=? AND source_seq=? AND source_member=0 AND role=?",
            )?
            .query_row(params![self.session, seq_column(request.seq), name(Role::Request)], |row| seq_of(row, OneValue))
            .optional()?;
        let Some(seq) = resolution else { return Ok(()) };
        let mut event = self.db.prepare_cached("SELECT body FROM events WHERE session_id=? AND seq=?")?;
        let mut read = |at| event.query_row(params![self.session, seq_column(at)], |row| json_at(row, OneValue));
        let Some(EventBody::ApprovalRequested { asked_by, .. }) = read(request.seq)? else { return Ok(()) };
        if asked_by.as_ref() == document
            && let Some(EventBody::ApprovalResolved { decision: Some(decision), .. }) = read(seq)?
            && matches!(*decision, Decision::Deny { .. } | Decision::KeepPlanning { .. })
        {
            self.link(Some(Occurrence { seq, member: 0 }), Role::Denial, None, None)?;
        }
        Ok(())
    }
}
