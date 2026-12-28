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
    /// Chats must still record an exit after archive closes admission. No other worker call gets
    /// permission to access a workspace through this check.
    pub(crate) fn can_observe_chat(
        &self,
        instance: &InstanceId,
        key: &str,
        chat: &SessionId,
    ) -> Result<bool, StoreError> {
        let sql = "SELECT EXISTS(SELECT 1 FROM instances i JOIN workspaces w ON w.instance_id = i.id
                  JOIN chats c ON c.workspace_id = w.id WHERE i.id = ? AND i.worker_key = ? AND i.stage = ?
                  AND w.status IN (?, ?) AND w.path IS NOT NULL AND c.id = ?)";
        let args = params![
            instance.as_str(),
            key,
            text_of(&InstanceStage::Ready),
            text_of(&WorkspaceStatus::Ready),
            text_of(&WorkspaceStatus::Archiving),
            chat.as_str()
        ];
        Ok(lock(&self.reader).query_row(sql, args, super::super::OneValue::read)?)
    }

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
                   LEFT JOIN chats s ON s.workspace_id = w.id AND s.id = ?6 AND s.closed_at_ms IS NULL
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

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use protocol::model::Workspace;

    use super::*;
    use crate::store::WorkspacePlacement;
    use crate::store::tests::store_with_session;

    /// The tests of recording a workspace's tools cover a chat that's closed and a worktree that isn't ready.
    #[test]
    fn a_worker_can_act_only_for_a_chat_in_its_workspace_and_only_with_its_key() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
        let w = store.get_workspace(&"w".into()).unwrap();
        let other = Workspace { id: "v".into(), name: "other".into(), instance_id: "v".into(), ..w };
        store.insert_workspace(&other, &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
        for instance in ["w", "v"] {
            let secret = instance.to_owned().into();
            assert!(store.instance_ticket(&instance.into(), &secret).unwrap());
            store.admit_worker(&secret, instance, Instant::now() + waiting::LIMIT).unwrap();
        }
        let scope = |instance: &str, key| {
            store.worker_scope(&instance.into(), key, Some(&"s".into())).unwrap().map(|(_, scope)| scope)
        };

        assert!(matches!(scope("w", "w"), Some(WorkerScope::Workspace(id)) if id == "w".into()));
        assert!(matches!(scope("v", "v"), Some(WorkerScope::ChatUnavailable)));
        assert!(scope("w", "v").is_none());

        let observes = |instance: &str, key| store.can_observe_chat(&instance.into(), key, &"s".into()).unwrap();
        assert!(observes("w", "w"));
        assert!(!observes("v", "v"));
        assert!(!observes("w", "v"));
    }
}
