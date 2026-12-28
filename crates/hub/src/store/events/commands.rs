//! Commands on connected computers, by the events that record them.

use hub_transcript::Role;
use protocol::computer::Refusal;
use protocol::event::{CommandEnd, EventBody, Printed};
use protocol::model::{Seq, SessionId};
use rusqlite::{Connection, params};

use super::{insert_scheduled, links};
use crate::store::{
    ByColumn, Columns, OneValue, Schedule, Store, StoreError, columns, lock, required_json_at, seq_column, seq_of,
};

pub(super) const BY_ID: &str = "SELECT seq FROM events INDEXED BY command_by_id
    WHERE session_id=? AND kind='command_asked'
    AND CASE WHEN json_valid(body) THEN json_extract(body,'$.id') END=? AND seq<? LIMIT 2";

const UNFINISHED: &str = "FROM events a INDEXED BY command_by_id WHERE a.kind='command_asked' AND NOT EXISTS (
    SELECT 1 FROM transcript_sources s INDEXED BY sources_of_item
    CROSS JOIN events e ON e.session_id=s.session_id AND e.seq=s.source_seq
    WHERE s.session_id=a.session_id AND s.seq=a.seq AND s.member=0 AND s.role=? AND e.kind='command_ended')";

const RECORDED_OF: &str = "SELECT e.body FROM transcript_sources s INDEXED BY sources_of_item
    CROSS JOIN events e ON e.session_id=s.session_id AND e.seq=s.source_seq
    WHERE s.session_id=? AND s.seq=? AND s.member=0 AND s.role=? ORDER BY e.seq";

columns! { struct Asked { session_id = "a.session_id", seq = "a.seq", body = "a.body" } }

impl Store {
    /// Returns false for a request the chat already shows, as when the agent asks a new hub about the same job.
    pub(crate) fn record_command(&self, chat: &mut Schedule, body: &EventBody) -> Result<bool, StoreError> {
        chat.change(self, |tx, session, now, _| {
            if let EventBody::CommandAsked { id, .. } = body
                && tx.prepare_cached(BY_ID)?.exists(params![session.as_str(), id.as_str(), i64::MAX])?
            {
                return Ok(false);
            }
            insert_scheduled(tx, session, now, None, body, None)?;
            Ok(true)
        })
    }

    /// An end for each command the last hub was carrying out, saying as much as its record does.
    pub(crate) fn ends_of_unfinished_commands(&self) -> Result<Vec<(SessionId, EventBody)>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement =
            conn.prepare(&format!("SELECT {} {UNFINISHED} ORDER BY a.session_id, a.seq", Asked::LIST))?;
        let mut rows = statement.query([links::name(Role::Command)])?;
        let c = Asked::at(0);
        let mut ends = Vec::new();
        while let Some(row) = rows.next()? {
            let chat = SessionId::from(row.at::<String>(c.session_id)?);
            let EventBody::CommandAsked { id, .. } = required_json_at(row, c.body)? else { continue };
            let end = end_of(&conn, &chat, seq_of(row, c.seq)?)?;
            ends.push((chat, EventBody::CommandEnded { id, end, printed: Printed::default() }));
        }
        Ok(ends)
    }
}

/// A command nobody had allowed can't have run. An open request expires with the hub that asked.
fn end_of(conn: &Connection, chat: &SessionId, asked: Seq) -> Result<CommandEnd, StoreError> {
    let mut statement = conn.prepare_cached(RECORDED_OF)?;
    let mut rows = statement.query(params![chat.as_str(), seq_column(asked), links::name(Role::Command)])?;
    let mut end = CommandEnd::Lost { started: false };
    while let Some(row) = rows.next()? {
        let body: EventBody = required_json_at(row, OneValue)?;
        if let EventBody::ApprovalRequested { approval_id, .. } = &body {
            let allowed = super::super::approvals::was_decided(conn, chat, approval_id)?;
            end = if allowed {
                CommandEnd::Lost { started: false }
            } else {
                CommandEnd::Refused { refusal: Refusal::Expired }
            };
        } else if matches!(body, EventBody::CommandStarted { .. }) {
            end = CommandEnd::Lost { started: true };
        }
    }
    Ok(end)
}
