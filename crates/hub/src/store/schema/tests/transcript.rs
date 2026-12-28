use protocol::capability::calls::output::Ended;
use protocol::client::reader::Document;
use protocol::client::window::{Filter, INITIAL_ITEMS, Window};
use protocol::event::diagnostic::Report;
use protocol::event::{Again, AgentRunState, EventBody};
use protocol::fixtures::{self, command_output, events};
use protocol::model::{Place, RunId, Seq};
use rusqlite::types::Null;
use rusqlite::{Connection, Statement, params};

use super::super::before::BEFORE_TRANSCRIPT;
use super::super::{migrate_to, open_connection, schema_version};
use crate::store::backup::files_in;
use crate::store::tests::store_with_session;
use crate::store::{OneValue, ReaderError, Store, StoreError};

fn old_log(db: &mut Connection, last_seq: usize) -> Statement<'_> {
    migrate_to(db, None, BEFORE_TRANSCRIPT).unwrap();
    db.execute_batch(&format!(
        "INSERT INTO projects (id,name,created_at_ms) VALUES ('p','site',0);
         INSERT INTO repositories (id,project_id,position,name,path) VALUES ('r','p',0,'web','/web');
         INSERT INTO workspaces (id,project_id,repository_id,name,branch,status,provider,instance_id,created_at_ms)
             VALUES ('w','p','r','ash','ash','ready','local','w',0);
         INSERT INTO chats (id,workspace_id,status,created_at_ms,updated_at_ms,last_seq)
             VALUES ('s','w','idle',0,0,{last_seq});
         INSERT INTO chat_execution (chat_id,agent) VALUES ('s','claude');",
    ))
    .unwrap();
    db.prepare(
        "INSERT INTO events(session_id,seq,place,subagent,kind,body,ts_ms,run,raw,occurred_at_ms,worker_clock,replayed)
         VALUES ('s',?1,?2,?3,?4,?5,42,7,'raw',41,1,1)",
    )
    .unwrap()
}

#[test]
fn an_upgrade_keeps_old_subagent_events_that_only_name_their_owner_in_the_column() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("older.db");
    {
        let mut db = open_connection(&path).unwrap();
        let mut insert = old_log(&mut db, 2);
        let old = r#"{"type":"agent_other","kind":"user/synthetic"}"#;
        insert.execute(params![1, 1, "child", "agent_other", old]).unwrap();
        insert.execute(params![2, 2, "child", "future", r#"{"type":"future"}"#]).unwrap();
    }
    let store = Store::open(&path, &dir.path().join("backups")).unwrap();
    let child = Document { chat: "s".into(), child: Some("child".into()) };
    let diagnostics = Window::Latest { count: INITIAL_ITEMS, filter: Filter::Diagnostics };
    let read = |window| store.subscription_batch(&child, window, Seq::default(), None).unwrap();
    let all = read(diagnostics);
    assert_eq!(all.items.iter().map(|item| item.order.id.seq.get()).collect::<Vec<_>>(), [1, 2]);
    let conversation = read(Window::LATEST);
    assert_eq!(conversation.items, all.items[1..]);
    let order = conversation.items[0].order;
    assert_eq!(store.reader_item(&child, order).unwrap().items, conversation.items);
    for other in [None, Some("sibling".into())] {
        let doc = Document { chat: child.chat.clone(), child: other };
        assert!(matches!(store.reader_item(&doc, order), Err(ReaderError::Missing)));
    }
}

#[test]
fn an_upgrade_pairs_results_only_with_calls_in_the_recorded_document() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("older.db");
    let result = |id, text| events::typed_result(id, command_output(text, Some(0), Ended::Exited), false);
    let rows = [
        (None, 1, events::command("m", "a", "pwd", None)),
        (Some("child"), 1, events::command("n", "b", "ls", None)),
        (Some("sibling"), 1, result("a", "unrelated")),
        (Some("child"), 2, result("b", "child")),
        (None, 2, result("a", "main")),
    ];
    {
        let mut db = open_connection(&path).unwrap();
        let mut insert = old_log(&mut db, rows.len());
        for (i, (owner, place, body)) in rows.iter().enumerate() {
            insert.execute(params![i + 1, place, owner, body.kind(), serde_json::to_string(body).unwrap()]).unwrap();
        }
    }
    let store = Store::open(&path, &dir.path().join("backups")).unwrap();
    let read = |child| {
        let doc = Document { chat: "s".into(), child };
        store.subscription_batch(&doc, Window::LATEST, Seq::default(), None).unwrap().items
    };
    for (owner, expected) in [(None, 5), (Some("child".into()), 4)] {
        let items = read(owner);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].reply.as_ref().unwrap().source.seq, Seq::new(expected));
        assert_eq!(items[1].paired, Some(items[0].order.id));
    }
    let sibling = read(Some("sibling".into()));
    assert_eq!(sibling.len(), 1);
    assert_eq!(sibling[0].paired, None);
}

#[test]
fn an_upgrade_does_not_hide_a_main_chat_failure_for_a_subagents_retry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("older.db");
    {
        let mut db = open_connection(&path).unwrap();
        let mut insert = old_log(&mut db, 2);
        let mut body = fixtures::request_failed("limited", None);
        insert.execute(params![1, 1, Null, body.kind(), serde_json::to_string(&body).unwrap()]).unwrap();
        let EventBody::RequestFailed { again, .. } = &mut body else { unreachable!() };
        *again = Some(Again { previous: Seq::FIRST, times: 2 });
        insert.execute(params![2, 1, "child", body.kind(), serde_json::to_string(&body).unwrap()]).unwrap();
    }
    let store = Store::open(&path, &dir.path().join("backups")).unwrap();
    let main = Document { chat: "s".into(), child: None };
    let page = store.subscription_batch(&main, Window::LATEST, Seq::default(), None).unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].said_in, None);
}

#[test]
fn an_upgrade_filters_the_same_events_as_live_recording_before_taking_the_window() {
    let bodies = [
        events::user_prompt("still visible"),
        EventBody::PromptDropped { prompt: Seq::FIRST },
        events::taken(Seq::FIRST),
        EventBody::AgentMode { mode: fixtures::plan_mode(), from: None },
        fixtures::turn_init(Some(fixtures::plan_mode())),
        EventBody::AgentState { state: AgentRunState::Idle },
        EventBody::AgentLimits { limits: Vec::new() },
        EventBody::AgentOther { kind: "progress".into(), subagent: None },
        events::subagent_context("child", 20),
        EventBody::AgentCompacting { written_chars: Some(17) },
        EventBody::Diagnostic { fact: Box::new(Report::HelperGap {}) },
    ];
    let doc = Document { chat: "s".into(), child: None };
    let dir = tempfile::tempdir().unwrap();
    let live = store_with_session(dir.path());
    let path = dir.path().join("older.db");
    {
        let mut db = open_connection(&path).unwrap();
        let mut insert = old_log(&mut db, bodies.len());
        for (i, body) in bodies.iter().enumerate() {
            insert.execute(params![i + 1, i + 1, Null, body.kind(), serde_json::to_string(body).unwrap()]).unwrap();
            live.append(&doc.chat, Some(RunId::new(7)), body, None, None, None).unwrap();
        }
    }

    let upgraded = Store::open(&path, &dir.path().join("backups")).unwrap();
    let read = |store: &Store, window| store.subscription_batch(&doc, window, Seq::default(), None).unwrap().visible;
    let conversation = read(&live, Window::LATEST);
    assert_eq!(conversation.iter().map(|order| order.id.seq.get()).collect::<Vec<_>>(), [1, 4]);
    assert_eq!(conversation[0].position, Place::new(3));
    assert_eq!(read(&upgraded, Window::LATEST), conversation);
    assert_eq!(read(&upgraded, Window::Latest { count: 2, filter: Filter::Conversation }), conversation);
    let diagnostics = Window::Latest { count: INITIAL_ITEMS, filter: Filter::Diagnostics };
    let all = read(&live, diagnostics);
    assert_eq!(all.len(), bodies.len());
    assert_eq!(read(&upgraded, diagnostics), all);
}

fn before(db: &mut Connection, output: &str) -> String {
    let mut insert = old_log(db, 4);
    let call = events::command("m", "c", "pwd", None);
    insert.execute(params![1, 1, Null, call.kind(), serde_json::to_string(&call).unwrap()]).unwrap();
    let result = events::typed_result("c", command_output(output, Some(0), Ended::Exited), false);
    let mut value = serde_json::to_value(&result).unwrap();
    value["future"] = serde_json::json!({"keep":"yes"});
    value["blocks"].as_array_mut().unwrap().push(serde_json::json!({"type":"future","extra":17}));
    let original = serde_json::to_string_pretty(&value).unwrap();
    insert.execute(params![2, 2, Null, result.kind(), original]).unwrap();
    let ended = r#"{"type":"task_changed","task":"t","change":"ended"}"#;
    insert.execute(params![3, 3, Null, "task_changed", ended]).unwrap();
    insert.execute(params![4, 4, Null, "assistant", "?".repeat(5000)]).unwrap();
    original
}

#[test]
fn an_upgrade_failure_keeps_the_old_log_and_retry_builds_output_links_and_order_together() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hub.db");
    let backups = dir.path().join("backups");
    let output = "🌱\n".repeat(15000);
    let mut db = open_connection(&path).unwrap();
    let original = before(&mut db, &output);
    let version = schema_version(&db).unwrap();
    // Fail after the split and link tables, before indexing the first item.
    db.execute_batch("CREATE TABLE transcript_items (dummy INTEGER)").unwrap();
    drop(db);

    assert!(matches!(Store::open(&path, &backups), Err(StoreError::Database(_))));
    let saved = files_in(&backups);
    assert_eq!(saved.len(), 1);
    let db = open_connection(&path).unwrap();
    for old in [&db, &Connection::open(backups.join(&saved[0])).unwrap()] {
        assert_eq!(schema_version(old).unwrap(), version);
        assert_eq!(
            old.query_row("SELECT body FROM events WHERE seq=2", [], OneValue::read::<String>).unwrap(),
            original
        );
        assert!(
            !old.prepare("SELECT 1 FROM sqlite_schema WHERE name IN ('command_output','transcript_calls')")
                .unwrap()
                .exists([])
                .unwrap()
        );
    }
    db.execute_batch("DROP TABLE transcript_items").unwrap();
    drop(db);

    let store = Store::open(&path, &backups).unwrap();
    let read = |limit| store.read_events(&"s".into(), Seq::new(2), 2, limit, true).unwrap();
    let bytes = original.len() as u64 + 3;
    assert_eq!(read(bytes).len(), 1);
    let log = read(bytes + 1);
    assert_eq!(log[0].body, serde_json::from_str::<EventBody>(&original).unwrap());
    assert_eq!(log[0].raw.as_deref(), Some("raw"));
    assert_eq!(log[0].run.unwrap().get(), 7);
    assert!(log[0].timing.unwrap().replayed);
    assert!(matches!(log[1].body, EventBody::TaskChanged { call: None, outcome: None, .. }));
    let db = store.reader.lock();
    let count = |sql| db.query_row(sql, [], OneValue::read::<usize>).unwrap();
    assert_eq!(count("SELECT count(*) FROM command_output"), 2);
    assert_eq!(count("SELECT count(*) FROM transcript_sources WHERE seq=1 AND source_seq=2 AND role='result'"), 1);
    assert_eq!(count("SELECT count(*) FROM transcript_items"), 5);
    assert_eq!(
        count(
            "SELECT count(*) FROM events WHERE seq=2 AND json_extract(body,'$.future.keep')='yes'
        AND json_extract(body,'$.blocks[1].extra')=17"
        ),
        1
    );
    assert_eq!(count("SELECT count(*) FROM events WHERE seq=4 AND length(body)=5000 AND original_bytes IS NULL"), 1);
    assert!(!db.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
}
