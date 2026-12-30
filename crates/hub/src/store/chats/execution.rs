use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::Settings;
use protocol::model::{ChatId, Title, WorkspaceId};
use protocol::prompt::{ModelSelection, Prompt};
use protocol::worker::executions::{AgentRun, Execution};
use rusqlite::{OptionalExtension, Row, params};

use super::super::scheduling::Commit;
use super::super::{
    ByColumn, Columns, Fact, Store, StoreError, columns, json_at, lock, required_json_at, text_at, text_of,
};

/// Read in the transaction that admits the prompt. A retry or a queue edit keeps the original choice.
pub(in crate::store) fn capture<F>(
    conn: &rusqlite::Connection,
    id: &ChatId,
    prompt: &mut Prompt<F>,
) -> Result<(), StoreError> {
    if prompt.selection.is_none() {
        prompt.selection = Some(Box::new(selection_on(conn, id)?));
    }
    Ok(())
}

columns! {
    struct Choice { agent, model, effort, speed } then { mode }
}

fn selection(row: &Row<'_>) -> rusqlite::Result<ModelSelection> {
    let c = Choice::at(0);
    Ok(ModelSelection {
        agent: text_at(row, c.agent)?,
        model: text_at(row, c.model)?,
        effort: text_at(row, c.effort)?,
        speed: text_at(row, c.speed)?,
    })
}

pub(super) fn selection_on(conn: &rusqlite::Connection, id: &ChatId) -> Result<ModelSelection, StoreError> {
    let query = format!("SELECT {} FROM chat_execution WHERE chat_id = ?", Choice::ROW);
    Ok(conn.prepare_cached(&query)?.query_row([id.as_str()], selection)?)
}

pub(crate) struct PromptTarget {
    pub workspace: WorkspaceId,
    pub current: ModelSelection,
    pub mode: ApprovalMode,
    pub run: Option<AgentRun>,
}

impl Store {
    pub(crate) fn chat_settings(&self, id: &ChatId) -> Result<(ModelSelection, ApprovalMode), StoreError> {
        let query = format!("SELECT {} FROM chat_execution WHERE chat_id = ?", Choice::LIST);
        let reader = lock(&self.reader);
        Ok(reader
            .prepare_cached(&query)?
            .query_row([id.as_str()], |row| Ok((selection(row)?, required_json_at(row, Choice::at(0).mode)?)))?)
    }

    /// Read what prompt validation needs at a single point, before asking for the model catalog.
    pub(crate) fn prompt_target(&self, id: &ChatId) -> Result<PromptTarget, StoreError> {
        columns! { struct Target { workspace_id, execution } }
        let c = Target::at(Choice::COUNT);
        let query = format!(
            "SELECT {}, {} FROM chat_execution a JOIN chats c ON c.id=a.chat_id
            LEFT JOIN scheduled_sessions s ON s.session_id=c.id WHERE c.id=?",
            Choice::LIST,
            Target::LIST
        );
        let reader = lock(&self.reader);
        reader
            .prepare_cached(&query)?
            .query_row([id.as_str()], |row| {
                Ok(PromptTarget {
                    workspace: row.at::<String>(c.workspace_id)?.into(),
                    current: selection(row)?,
                    mode: required_json_at(row, Choice::at(0).mode)?,
                    run: json_at::<Execution>(row, c.execution)?.and_then(|e| e.run),
                })
            })
            .optional()?
            .ok_or_else(|| StoreError::NotFound { kind: "chat", id: id.to_string() })
    }
}

/// Save settings and an optional explicit rename together. Leave omitted fields alone.
pub(in super::super) fn set_settings(
    tx: &Commit<'_>,
    id: &ChatId,
    change: &Settings,
    title: Option<&Title>,
    configuring: bool,
) -> Result<(), StoreError> {
    let Settings { model, mode, effort, speed, .. } = change;
    if let Some(model) = model
        && tx.execute(
            "UPDATE chat_execution SET model = ?1 WHERE chat_id = ?2 AND model IS NOT ?1",
            params![model.as_str(), id.as_str()],
        )? != 0
    {
        tx.forget_cache();
    }
    if mode.is_some() || effort.is_some() || speed.is_some() {
        tx.execute(
            "UPDATE chat_execution
                 SET mode = COALESCE(?, mode), effort = COALESCE(?, effort),
                     speed = COALESCE(?, speed)
                 WHERE chat_id = ?",
            params![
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
        tx.changed(Fact::Title);
    }
    Ok(())
}
