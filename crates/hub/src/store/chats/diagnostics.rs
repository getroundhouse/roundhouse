//! The current diagnostic page and its log cutoff must describe the same commit.
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::Effort;
use protocol::model::{AccountSource, ChatId, ModelName, Seq, WorkspaceId};

use super::super::scheduling::{Activity, end_of_log};
use super::super::{Columns, Store, StoreError, columns, lock, maybe_text_at, required_json_at, text_at};

pub(crate) struct DiagnosticChat {
    pub id: ChatId,
    pub workspace_id: WorkspaceId,
    pub last_seq: Seq,
    pub activity: Activity,
    pub model: ModelName,
    pub effort: Effort,
    pub mode: ApprovalMode,
    pub account_source: Option<AccountSource>,
}

impl Store {
    pub(crate) fn diagnostic_chat(&self, id: ChatId) -> Result<DiagnosticChat, StoreError> {
        columns! { struct Details { model,effort,mode, account_source } }
        let mut reader = lock(&self.reader);
        let tx = reader.transaction()?;
        let workspace_id = super::workspace_of(&tx, &id)?;
        let last_seq = end_of_log(&tx, &id)?;
        let activity = Activity::read(&tx, &id)?;
        let c = Details::at(0);
        let query = format!("SELECT {} FROM chat_execution WHERE chat_id=?", Details::LIST);
        let (model, effort, mode, account_source) = tx.query_row(&query, [id.as_str()], |row| {
            Ok((
                text_at(row, c.model)?,
                text_at(row, c.effort)?,
                required_json_at(row, c.mode)?,
                maybe_text_at(row, c.account_source)?,
            ))
        })?;
        Ok(DiagnosticChat { id, workspace_id, last_seq, activity, model, effort, mode, account_source })
    }
}
