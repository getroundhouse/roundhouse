use hub_transcript::{Occurrence, Role, Turn};
use protocol::model::{SubagentId, ToolUseId};
use rusqlite::{OptionalExtension, params};

use super::recording::Index;
use crate::store::{OneValue, StoreError, seq_of};

impl Index<'_> {
    pub(super) fn start(&self, id: &ToolUseId, child: &SubagentId) -> Result<(), StoreError> {
        if child.as_str().is_empty() {
            return Ok(());
        }
        let reported = self.resolve(id)?;
        let first: Option<String> = self
            .db
            .prepare_cached(
                "SELECT c.call FROM transcript_sources s INDEXED BY child_launch
                 CROSS JOIN transcript_calls c ON c.session_id=s.session_id AND c.seq=s.seq AND c.member=s.member
                 WHERE s.session_id=? AND s.child=? AND s.role='launch' AND s.seq IS NOT NULL LIMIT 1",
            )?
            .query_row(params![self.session, child.as_str()], OneValue::read)
            .optional()?;
        let (role, turn) = match first {
            None => {
                let used = if let Some(call) = &reported { self.has(call.at, Role::Launch)? } else { false };
                (Role::Launch, Turn::first(child, reported.as_ref(), used))
            }
            Some(original) => {
                let turn = if let Some(site) = self.resolve(&original.into())? {
                    Turn::again(child, &site, reported.as_ref())
                } else {
                    Turn::default()
                };
                (Role::Restart, turn)
            }
        };
        self.link(turn.launch, role, None, Some(child))?;
        if let Some(cause) = turn.cause
            && !self.has(cause, Role::Cause)?
        {
            self.link(Some(cause), Role::Cause, None, None)?;
        }
        Ok(())
    }

    pub(super) fn end(&self, child: &SubagentId) -> Result<(), StoreError> {
        let start = self
            .db
            .prepare_cached(
                "SELECT source_seq FROM transcript_sources INDEXED BY child_starts
                 WHERE session_id=? AND child=? ORDER BY source_seq DESC LIMIT 1",
            )?
            .query_row(params![self.session, child.as_str()], |row| seq_of(row, OneValue))
            .optional()?;
        if let Some(seq) = start {
            let at = Occurrence { seq, member: 0 };
            if !self.has(at, Role::Report)? && self.compatible(seq)? {
                self.link(Some(at), Role::Report, None, None)?;
            }
        }
        Ok(())
    }
}
