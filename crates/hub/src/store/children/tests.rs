use protocol::fixtures;
use protocol::model::{ChildStatus, ChildWorktree, Rev};
use rusqlite::params;

use crate::store::tests::store_with_session;
use crate::store::{OneValue, Record, Store, lock};

impl Store {
    /// As a hub that makes them would.
    pub(crate) fn insert_child(&self, child: &ChildWorktree) {
        let state = match child.status {
            ChildStatus::Creating => "creating",
            ChildStatus::Ready => "ready",
            ChildStatus::Removed { .. } | ChildStatus::Unknown => panic!("one that's there or being made"),
        };
        let insert = "INSERT INTO child_worktrees
            (id, workspace_id, path, branch, session_id, made_by, created_at_ms, state, ask_key)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?1)";
        let values = params![
            child.id.as_str(),
            child.workspace_id.as_str(),
            child.path,
            child.branch.as_str(),
            child.session_id.as_str(),
            serde_json::to_string(&child.made_by).unwrap(),
            child.created_at_ms,
            state,
        ];
        lock(&self.writer).execute(insert, values).unwrap();
    }

    pub(crate) fn child_rev(&self, id: &str) -> Rev {
        let rev: i64 =
            lock(&self.reader).query_row("SELECT rev FROM child_worktrees WHERE id = ?", [id], OneValue::read).unwrap();
        Rev::new(rev.try_into().unwrap())
    }
}

#[test]
fn those_there_or_being_made_are_listed_and_a_removed_one_keeps_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let ready = fixtures::child_worktree("ready");
    let making = |id: &str| ChildWorktree { status: ChildStatus::Creating, ..fixtures::child_worktree(id) };
    for child in [ready.clone(), fixtures::child_worktree("removed"), making("making")] {
        store.insert_child(&child);
    }

    assert!(store.child_removed(&"removed".into()).unwrap());

    let listed =
        store.children_of(&"w".into()).unwrap().into_iter().map(|child| ChildWorktree { rev: Rev::default(), ..child });
    assert_eq!(listed.collect::<Vec<_>>(), [ready, making("making")]);
    let there = store.records_there().unwrap();
    let on_record = |id: &str| there.has(&Record::ChildWorktree(id.into()));
    assert_eq!(["ready", "removed", "making"].map(on_record), [true; 3]);
}
