use protocol::capability::settings::Settings;
use protocol::model::{ModelName, RunId, SessionId, Title};
use protocol::prompt::{ModelSelection, Prompt};
use rusqlite::{OptionalExtension, Transaction, params};

use super::super::{ByColumn, Columns, Saved, Store, StoreError, columns, lock, text_of};

/// Read in the transaction that admits the prompt. A retry or a queue edit keeps the original choice.
pub(in crate::store) fn capture<F>(
    conn: &rusqlite::Connection,
    id: &SessionId,
    prompt: &mut Prompt<F>,
) -> Result<(), StoreError> {
    if prompt.selection.is_none() {
        prompt.selection = Some(Box::new(selection_on(conn, id)?));
    }
    Ok(())
}

pub(super) fn selection_on(conn: &rusqlite::Connection, id: &SessionId) -> Result<ModelSelection, StoreError> {
    columns! { struct Choice { agent, model, effort, speed } }
    let c = Choice::at(0);
    let query = format!("SELECT {} FROM chat_execution WHERE chat_id = ?", Choice::LIST);
    let selection = conn.prepare_cached(&query)?.query_row([id.as_str()], |row| {
        Ok(ModelSelection {
            agent: super::super::text_at(row, c.agent)?,
            model: super::super::text_at(row, c.model)?,
            effort: super::super::text_at(row, c.effort)?,
            speed: super::super::text_at(row, c.speed)?,
        })
    })?;
    Ok(selection)
}

impl Store {
    /// The run that last recorded what its worker numbered, and its number.
    pub fn recorded_from_worker(&self, id: &SessionId) -> Result<Option<(RunId, u64)>, StoreError> {
        columns! {
            struct Recorded { recorded_run, recorded_through }
        }
        let c = Recorded::at(0);
        let found: Option<(Option<i64>, Option<i64>)> = lock(&self.reader)
            .query_row(
                &format!("SELECT {} FROM chat_execution WHERE chat_id = ?", Recorded::LIST),
                [id.as_str()],
                |row| Ok((row.at(c.recorded_run)?, row.at(c.recorded_through)?)),
            )
            .optional()?;
        Ok(match found {
            Some((Some(run), Some(through))) => Some((RunId::new(run.cast_unsigned()), through.cast_unsigned())),
            _ => None,
        })
    }

    /// Changes the session's settings as [`set_settings`] says, where no event says they changed.
    pub fn set_session_settings(
        &self,
        id: &SessionId,
        change: &Settings,
        title: Option<&Title>,
    ) -> Result<(), StoreError> {
        let mut conn = lock(&self.writer);
        let tx = conn.transaction()?;
        set_settings(&tx, id, change, title, true)?;
        self.commit_rpc(tx, || Saved::Session(id.clone()))
    }
}

/// Save settings and an optional explicit rename together. Leave omitted fields alone.
pub(in super::super) fn set_settings(
    tx: &Transaction<'_>,
    id: &SessionId,
    change: &Settings,
    title: Option<&Title>,
    configuring: bool,
) -> Result<(), StoreError> {
    let Settings { model, mode, effort, speed, .. } = change;
    if model.is_some() || mode.is_some() || effort.is_some() || speed.is_some() {
        tx.execute(
            "UPDATE chat_execution
                 SET model = COALESCE(?, model), mode = COALESCE(?, mode), effort = COALESCE(?, effort),
                     speed = COALESCE(?, speed)
                 WHERE chat_id = ?",
            params![
                model.as_ref().map(ModelName::as_str),
                mode.as_ref().map(serde_json::to_string).transpose()?,
                effort.as_ref().map(text_of),
                speed.as_ref().map(text_of),
                id.as_str()
            ],
        )?;
    }
    if configuring && (model.is_some() || effort.is_some() || speed.is_some()) {
        super::composer::seed_composer(tx, id)?;
    }
    if let Some(title) = title {
        tx.execute(
            "UPDATE chats SET title = ?, title_source = ? WHERE id = ?",
            params![title.as_str(), text_of(&protocol::model::TitleSource::ByHand), id.as_str()],
        )?;
    }
    Ok(())
}
