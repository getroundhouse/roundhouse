//! Who started a workspace or a chat, kept on its row in `StartedBy`'s serde form, and NULL for the person, as for
//! every one from before the hub kept it.

use std::collections::BTreeMap;

use protocol::client::related_records::{Start, Target};
use protocol::model::{ChatId, StartedBy};
use rusqlite::Row;

use super::{At, ByColumn, Columns, columns};

columns! { struct Destination { id, started_by } }

/// One it can't read is a starter this build doesn't know, rather than the person.
pub(super) fn started_by_at(row: &Row<'_>, column: impl At) -> rusqlite::Result<StartedBy> {
    let Some(json) = row.at::<Option<String>>(column)? else { return Ok(StartedBy::Person) };
    Ok(serde_json::from_str(&json).unwrap_or(StartedBy::Unknown))
}

pub(super) fn started_by_column(started_by: &StartedBy) -> serde_json::Result<Option<String>> {
    (!started_by.is_person()).then(|| serde_json::to_string(started_by)).transpose()
}

pub(super) fn starts_by(conn: &rusqlite::Connection, caller: &ChatId) -> rusqlite::Result<Vec<Start>> {
    let c = Destination::at(0);
    let mut starts = BTreeMap::new();
    // A workspace takes precedence over its first chat even if the chat acquired its caller later.
    for (table, workspace) in [("workspaces", true), ("chats", false)] {
        let mut statement = conn.prepare_cached(&format!(
            "SELECT {} FROM {table}
             WHERE started_by IS NOT NULL AND
                   CASE WHEN json_valid(started_by) THEN json_extract(started_by, '$.session_id') END = ?
             ORDER BY created_at_ms, id",
            Destination::LIST
        ))?;
        let mut rows = statement.query([caller.as_str()])?;
        while let Some(row) = rows.next()? {
            if let StartedBy::Chat { call: Some(call), .. } = started_by_at(row, c.started_by)? {
                let id = row.at::<String>(c.id)?;
                let target = if workspace { Target::Workspace(id.into()) } else { Target::Chat(id.into()) };
                starts.entry(call).or_insert(target);
            }
        }
    }
    Ok(starts.into_iter().map(|(call, target)| Start { call, target }).collect())
}

#[cfg(test)]
mod tests {
    use protocol::client::related_records::{Start, Target};
    use protocol::model::{ChatId, StartedBy, ToolUseId, Workspace};
    use rusqlite::Connection;

    use super::super::columns::OneValue;
    use super::super::older::store_from_before;
    use super::super::schema::BEFORE_STARTED_BY;
    use super::super::tests::{another_workspace, new_chat, store_with_chat};
    use super::super::{Creation, WorkspacePlacement};

    #[test]
    fn a_late_workspace_start_replaces_only_its_callers_chat_destination() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_chat(dir.path());
        let caller = ChatId::from("s");
        let call = ToolUseId::from("make");
        let mut chat = new_chat("first", "w");
        chat.by = StartedBy::Chat { chat_id: caller.clone(), call: Some(call.clone()) };
        store.create_chat(&chat, Creation::Seed).unwrap().unwrap();
        let mut workspace = store.get_workspace(&chat.workspace).unwrap();
        let mut changes = store.watch(crate::store::View::Related(caller.clone()));
        let other = store.watch(crate::store::View::Related(chat.id.clone()));
        let starts = || store.list_related_records(&caller).unwrap().starts;
        let first = Start { call: call.clone(), target: Target::Chat(chat.id.clone()) };
        assert_eq!(starts(), std::slice::from_ref(&first));

        workspace.started_by = chat.by;
        store.seed_update_workspace(&workspace).unwrap();
        assert!(changes.has_changed().unwrap());
        changes.borrow_and_update();
        assert_eq!(starts(), [Start { call, target: Target::Workspace(workspace.id.clone()) }]);

        workspace.started_by = StartedBy::Person;
        store.seed_update_workspace(&workspace).unwrap();
        assert!(changes.has_changed().unwrap());
        assert_eq!(starts(), [first]);
        assert!(!other.has_changed().unwrap());
    }

    /// Kept NULL for the person. One that can't be read is one this build doesn't know, and changing one moves its
    /// record's revision.
    #[test]
    fn who_started_a_workspace_or_a_chat_is_kept_and_every_one_from_before_is_the_persons() {
        let dir = tempfile::tempdir().unwrap();
        let mode = serde_json::to_string(&protocol::fixtures::full_access()).unwrap();
        let rows = format!(
            "INSERT INTO sessions (id, workspace_id, agent, model, mode, effort, status, created_at_ms, updated_at_ms)
                 VALUES ('s', 'w', 'claude', 'sonnet', '{mode}', 'high', 'idle', 0, 0);"
        );
        let store = store_from_before(dir.path(), BEFORE_STARTED_BY, &rows);
        let by_a_chat = StartedBy::Chat { chat_id: "s".into(), call: Some("toolu_1".into()) };
        let started =
            Workspace { name: "birch".into(), started_by: by_a_chat.clone(), ..protocol::fixtures::workspace("w2") };
        let mut chat = new_chat("s2", "w");
        chat.by = by_a_chat.clone();

        store.insert_workspace(&started, &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
        store.create_chat(&chat, Creation::Seed).unwrap().unwrap();
        another_workspace(&store, "w3");

        let workspace = |id: &str| store.get_workspace(&id.into()).unwrap();
        let chat = |id: &str| store.chat(&id.into()).unwrap();
        assert_eq!((workspace("w").started_by, chat("s").started_by), (StartedBy::Person, StartedBy::Person));
        assert_eq!((workspace("w2").started_by, chat("s2").started_by), (by_a_chat.clone(), by_a_chat));
        assert_eq!(workspace("w3").started_by, StartedBy::Person);
        let conn = Connection::open(dir.path().join("hub.db")).unwrap();
        let kept: Vec<Option<String>> = conn
            .prepare("SELECT started_by FROM workspaces ORDER BY id")
            .unwrap()
            .query_map([], OneValue::read)
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let by_s = r#"{"by":"session","session_id":"s","call":"toolu_1"}"#.to_string();
        assert_eq!(kept, [None, Some(by_s), None]);
        let (workspace_rev, chat_rev) = (workspace("w").rev, chat("s").rev);
        conn.execute_batch(
            "UPDATE workspaces SET started_by = 'not JSON' WHERE id = 'w';
             UPDATE chats SET started_by = '{\"by\":\"a_schedule\"}' WHERE id = 's';",
        )
        .unwrap();
        assert_eq!((workspace("w").started_by, chat("s").started_by), (StartedBy::Unknown, StartedBy::Unknown));
        assert!(workspace("w").rev > workspace_rev && chat("s").rev > chat_rev, "each moved its revision");
    }
}
