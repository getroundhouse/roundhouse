use protocol::model::{InstanceId, ProviderName, SessionId, WorkspaceId, WorkspaceStatus};
use rusqlite::{Connection, OptionalExtension, params};

use super::super::{ByColumn, Columns, Store, StoreError, columns, lock, text_of};
use super::InstanceStage;

pub(crate) enum WorkerScope {
    Workspace(WorkspaceId),
    WithoutWorkspace,
    ChatUnavailable,
}

columns! {
    struct ScopeColumns { provider = "i.provider", workspace = "w.id", open_chat = "s.id IS NOT NULL" }
}

impl Store {
    /// Recheck the binding without ever spending another ticket. A worker can serve an image or a project
    /// without having a workspace whose agents may ask the hub for access.
    pub(crate) fn worker_scope(
        &self,
        instance: &InstanceId,
        key: &str,
        chat: Option<&SessionId>,
    ) -> Result<Option<(ProviderName, WorkerScope)>, StoreError> {
        Self::scope_on(&lock(&self.reader), instance, key, chat)
    }

    pub(in crate::store) fn scope_on(
        conn: &Connection,
        instance: &InstanceId,
        key: &str,
        chat: Option<&SessionId>,
    ) -> Result<Option<(ProviderName, WorkerScope)>, StoreError> {
        let sql = format!(
            "SELECT {} FROM instances i LEFT JOIN workspaces w
                   ON w.instance_id = i.id AND w.status = ?3 AND w.path IS NOT NULL AND i.stage = ?5
                   LEFT JOIN sessions s ON s.workspace_id = w.id AND s.id = ?6 AND s.closed_at_ms IS NULL
                   WHERE i.id = ?1 AND i.worker_key = ?2 AND i.stage != ?4",
            ScopeColumns::LIST
        );
        let args = params![
            instance.as_str(),
            key,
            text_of(&WorkspaceStatus::Ready),
            text_of(&InstanceStage::Destroying),
            text_of(&InstanceStage::Ready),
            chat.map(SessionId::as_str)
        ];
        let scope = conn
            .query_row(&sql, args, |row| {
                let c = ScopeColumns::at(0);
                let scope = match row.at::<Option<String>>(c.workspace)? {
                    Some(_) if chat.is_some() && !row.at::<bool>(c.open_chat)? => WorkerScope::ChatUnavailable,
                    Some(id) => WorkerScope::Workspace(id.into()),
                    None => WorkerScope::WithoutWorkspace,
                };
                Ok((row.at::<String>(c.provider)?.into(), scope))
            })
            .optional()?;
        Ok(scope)
    }
}
