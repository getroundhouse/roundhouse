use hub_transcript::{Association, Role, Task};
use protocol::model::ToolUseId;
use rusqlite::{OptionalExtension, params};

use super::recording::{Index, name};
use crate::store::{ByColumn, Columns, OneValue, StoreError, columns, seq_column};

columns! { struct Binding { call = "c.call", role = "s.role" } }

impl Index<'_> {
    pub(super) fn task(&self, task: &Task<'_>) -> Result<(), StoreError> {
        if task.id.as_str().is_empty() {
            return Ok(());
        }
        let mut query = self.db.prepare_cached(&format!(
            "SELECT {} FROM transcript_sources s INDEXED BY sources_of_task
            LEFT JOIN transcript_calls c ON c.session_id=s.session_id AND c.seq=s.seq AND c.member=s.member
            WHERE s.session_id=? AND s.task=?",
            Binding::LIST
        ))?;
        let mut rows = query.query(params![self.session, task.id.as_str()])?;
        let c = Binding::at(0);
        let mut prior = None;
        let mut ended = false;
        while let Some(row) = rows.next()? {
            let Some(id) = row.at::<Option<String>>(c.call)? else { return Ok(()) };
            prior = Some(ToolUseId::from(id));
            ended |= super::role(&row.at::<String>(c.role)?) == Some(Role::Outcome);
        }
        let (id, role) = match task.association(prior.as_ref(), ended) {
            Association::Ignore => return Ok(()),
            Association::Conflict => return self.link(None, Role::Task, Some(task.id), None),
            Association::Check(id, role) => (id, role),
        };
        let Some(site) = self.resolve(id)? else { return Ok(()) };
        let launched = if site.launch && task.child.is_some() {
            self.db
                .prepare_cached(
                    "SELECT child FROM transcript_sources
                WHERE session_id=? AND seq=? AND member=? AND role=?",
                )?
                .query_row(
                    params![self.session, seq_column(site.at.seq), site.at.member, name(Role::Launch)],
                    OneValue::read::<String>,
                )
                .optional()?
                .map(Into::into)
        } else {
            None
        };
        if task.agrees(&site, launched.as_ref()) {
            self.link(Some(site.at), role, Some(task.id), None)?;
        }
        Ok(())
    }
}
