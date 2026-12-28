//! What a follow follows, as its row keeps it: its kind in `kind`, as `FollowOf`'s `kind` names it, since a chat's
//! record reads its follows from the columns, and the kind's own fields in the columns a follow of pull requests fills,
//! or, for a start or chat, its ID in `followed`.

use protocol::model::{Follow, FollowOf, FollowUntil, PullRequestFollow};
use rusqlite::Row;
use serde::{Deserialize, Serialize};

use super::super::{ByColumn, json_from, text_at};
use super::FollowColumns;

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    PullRequests,
    Start,
    Chat,
    /// One a newer hub follows.
    #[serde(other)]
    Unknown,
}

/// What a follow keeps in the columns every row has. One of a kind other than pull requests keeps `number` 0 and
/// `until` done, which it doesn't read.
pub(super) struct KindColumns<'a> {
    pub(super) kind: Kind,
    pub(super) number: u64,
    pub(super) until: FollowUntil,
    pub(super) followed: Option<&'a str>,
}

/// One of a kind this hub doesn't know says nothing in them, and reads back as it was.
pub(super) fn kind_columns(follow: &Follow) -> KindColumns<'_> {
    let (number, until) = (0, FollowUntil::Done);
    match &follow.of {
        FollowOf::PullRequests(followed) => {
            KindColumns { kind: Kind::PullRequests, number: followed.number, until: followed.until, followed: None }
        }
        FollowOf::Start { workspace } => {
            KindColumns { kind: Kind::Start, number, until, followed: Some(workspace.as_str()) }
        }
        FollowOf::Chat { session } => KindColumns { kind: Kind::Chat, number, until, followed: Some(session.as_str()) },
        FollowOf::Unknown => KindColumns { kind: Kind::Unknown, number, until, followed: None },
    }
}

pub(super) fn followed_at(row: &Row<'_>, c: &FollowColumns) -> rusqlite::Result<FollowOf> {
    Ok(match text_at(row, c.kind)? {
        Kind::PullRequests => FollowOf::PullRequests(PullRequestFollow {
            number: row.at(c.number)?,
            until: text_at(row, c.until)?,
            watch: row.at::<Option<String>>(c.watch)?.map(|json| json_from(c.watch, &json)).transpose()?,
        }),
        Kind::Start => FollowOf::Start { workspace: row.at::<String>(c.followed)?.into() },
        Kind::Chat => FollowOf::Chat { session: row.at::<String>(c.followed)?.into() },
        Kind::Unknown => FollowOf::Unknown,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use protocol::model::{FollowOf, FollowUntil, PullRequestFollow};
    use rusqlite::Connection;

    use super::super::super::columns::OneValue;
    use super::super::super::older::store_from_before;
    use super::super::super::schema::BEFORE_FOLLOW_KINDS;
    use super::super::super::tests::idle_session;

    /// Open or ended, as the store reads one, and as its chat's record lists an open one. The hub reads the pull
    /// requests of a workspace with one open, and not of one whose open follow is of another kind, which this build
    /// doesn't know.
    #[test]
    fn every_follow_kept_before_kinds_follows_pull_requests() {
        let dir = tempfile::tempdir().unwrap();
        let mode = serde_json::to_string(&idle_session(1).session.mode).unwrap();
        let chat = |id: &str, workspace: &str| {
            format!("('{id}', '{workspace}', 'claude', 'sonnet', '{mode}', 'high', 'idle', 0, 0)")
        };
        let rows = format!(
            "INSERT INTO workspaces (id, repo_id, name, branch, status, provider, instance_id, created_at_ms)
                 VALUES ('v', 'r', 'birch', 'birch', 'ready', 'local', 'v', 0);
             INSERT INTO sessions (id, workspace_id, agent, model, mode, effort, status, created_at_ms, updated_at_ms)
                 VALUES {}, {};
             INSERT INTO follows (id, session_id, workspace_id, number, until, started_at_ms, ended_at_ms, ended, told_by)
                 VALUES ('open', 's', 'w', 7, 'checks', 1, NULL, NULL, 'queue'),
                     ('ended', 's', 'w', 6, 'merged', 1, 2, 'merged', 'queue'),
                     ('other', 't', 'v', 8, 'done', 1, NULL, NULL, 'queue');",
            chat("s", "w"),
            chat("t", "v"),
        );
        let store = store_from_before(dir.path(), BEFORE_FOLLOW_KINDS, &rows);
        let conn = Connection::open(dir.path().join("hub.db")).unwrap();
        let kept = "SELECT kind FROM follows WHERE followed IS NULL ORDER BY id";
        let kinds: Vec<String> =
            conn.prepare(kept).unwrap().query_map([], OneValue::read).unwrap().collect::<Result<_, _>>().unwrap();

        conn.execute("UPDATE follows SET kind = 'a_schedule', followed = 'u' WHERE id = 'other'", []).unwrap();

        assert_eq!(kinds, ["pull_requests"; 3], "with nothing else followed");
        let of = |number, until| FollowOf::PullRequests(PullRequestFollow { number, until, watch: None });
        let (open, ended) = (of(7, FollowUntil::Checks), of(6, FollowUntil::Merged));
        let read = ["open", "ended", "other"].map(|id| store.follow(&id.into()).unwrap().of);
        assert_eq!(read, [open.clone(), ended, FollowOf::Unknown]);
        let listed = store.get_session(&"s".into()).unwrap().session.follows;
        assert_eq!(listed.into_iter().map(|follow| follow.of).collect::<Vec<_>>(), [open]);
        assert_eq!(store.workspaces_with_follows().unwrap(), HashSet::from(["w".into()]), "not v");
    }
}
