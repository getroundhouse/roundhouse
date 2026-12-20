//! Who started a workspace or a chat, kept on its row in `StartedBy`'s serde form, and NULL for the person, as for
//! every one from before the hub kept it.

use protocol::model::StartedBy;
use rusqlite::Row;

use super::{At, ByColumn};

/// One it can't read is a starter this build doesn't know, rather than the person.
pub(super) fn started_by_at(row: &Row<'_>, column: impl At) -> rusqlite::Result<StartedBy> {
    let Some(json) = row.at::<Option<String>>(column)? else { return Ok(StartedBy::Person) };
    Ok(serde_json::from_str(&json).unwrap_or(StartedBy::Unknown))
}

pub(super) fn started_by_column(started_by: &StartedBy) -> serde_json::Result<Option<String>> {
    (!started_by.is_person()).then(|| serde_json::to_string(started_by)).transpose()
}

#[cfg(test)]
mod tests {
    use protocol::model::{Session, StartedBy, Workspace};
    use rusqlite::Connection;

    use super::super::columns::OneValue;
    use super::super::older::store_from_before;
    use super::super::schema::BEFORE_STARTED_BY;
    use super::super::tests::{another_workspace, idle_session};
    use super::super::{StoredSession, WorkspacePlacement};

    /// Kept NULL for the person. One that can't be read is one this build doesn't know, and changing one moves its
    /// record's revision.
    #[test]
    fn who_started_a_workspace_or_a_chat_is_kept_and_every_one_from_before_is_the_persons() {
        let dir = tempfile::tempdir().unwrap();
        let mode = serde_json::to_string(&idle_session(1).session.mode).unwrap();
        let rows = format!(
            "INSERT INTO sessions (id, workspace_id, agent, model, mode, effort, status, created_at_ms, updated_at_ms)
                 VALUES ('s', 'w', 'claude', 'sonnet', '{mode}', 'high', 'idle', 0, 0);"
        );
        let store = store_from_before(dir.path(), BEFORE_STARTED_BY, &rows);
        let by_a_chat = StartedBy::Session { session_id: "s".into(), call: Some("toolu_1".into()) };
        let started =
            Workspace { name: "birch".into(), started_by: by_a_chat.clone(), ..protocol::fixtures::workspace("w2") };
        let chat = StoredSession {
            session: Session { id: "s2".into(), started_by: by_a_chat.clone(), ..idle_session(1).session },
            ..idle_session(1)
        };

        store.insert_workspace(&started, &WorkspacePlacement::local_checkout("/repo"), None).unwrap();
        store.insert_session(&chat, None).unwrap();
        another_workspace(&store, "w3");

        let workspace = |id: &str| store.get_workspace(&id.into()).unwrap();
        let session = |id: &str| store.get_session(&id.into()).unwrap().session;
        assert_eq!((workspace("w").started_by, session("s").started_by), (StartedBy::Person, StartedBy::Person));
        assert_eq!((workspace("w2").started_by, session("s2").started_by), (by_a_chat.clone(), by_a_chat));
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
        let (workspace_rev, session_rev) = (workspace("w").rev, session("s").rev);
        conn.execute_batch(
            "UPDATE workspaces SET started_by = 'not JSON' WHERE id = 'w';
             UPDATE sessions SET started_by = '{\"by\":\"a_schedule\"}' WHERE id = 's';",
        )
        .unwrap();
        assert_eq!((workspace("w").started_by, session("s").started_by), (StartedBy::Unknown, StartedBy::Unknown));
        assert!(workspace("w").rev > workspace_rev && session("s").rev > session_rev, "each moved its revision");
    }
}
