use protocol::capability::settings::{Effort, Settings};
use protocol::model::{AccountSource, AgentKind, Rev, RunId, Seq, Title};

use super::super::before::BEFORE_CHAT_EXECUTION;
use super::super::{migrate_to, open_connection};
use crate::store::tests::{idle_session, store_with_session};
use crate::store::{Initialized, Made, OneValue, SessionChange, Store, StoreError};

fn check_composer(chat: &protocol::model::Session) {
    let choice = chat.composer.as_ref().unwrap();
    assert_eq!(choice.selection, protocol::prompt::ModelSelection::execution(chat));
    assert_eq!(choice.origin, protocol::prompt::SelectionOrigin::Unknown);
}

#[test]
fn separating_execution_keeps_each_chat_its_history_and_its_next_launch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hub.db");
    let mut conn = open_connection(&path).unwrap();
    migrate_to(&mut conn, None, BEFORE_CHAT_EXECUTION).unwrap();
    let mode = serde_json::to_string(&protocol::fixtures::plan_mode()).unwrap();
    conn.execute_batch(&format!(
        r#"INSERT INTO projects (id,name,created_at_ms) VALUES ('p','site',0);
           INSERT INTO repositories (id,project_id,position,name,path) VALUES ('r','p',0,'web','/web');
           INSERT INTO workspaces (id,project_id,repository_id,name,branch,status,provider,instance_id,created_at_ms)
               VALUES ('w','p','r','ash','ash','ready','local','w',0);
           INSERT INTO sessions (id,workspace_id,agent,model,mode,effort,status,created_at_ms,updated_at_ms,
                                 agent_session_id,agent_opened)
               VALUES ('s','w','claude','sonnet','{mode}','high','idle',1,2,'native',1),
                      ('new','w','codex','other','{mode}','medium','idle',3,3,'reserved',0);
           UPDATE sessions SET account_id='a', account_source='hub', placed_automatically=1,
               recorded_run=7, recorded_through=13, last_seq=1, untaken='[1]', queue_held=1,
               queued='[{{"client_msg_id":"later","text":"review"}}]' WHERE id='s';
           INSERT INTO events (session_id,seq,ts_ms,kind,place,body)
               VALUES ('s',1,2,'user_prompt',1,'{{"type":"user_prompt","text":"go"}}');"#
    ))
    .unwrap();
    let before = conn.query_row("SELECT rev FROM sessions WHERE id='s'", [], OneValue::read).unwrap();
    migrate_to(&mut conn, None, BEFORE_CHAT_EXECUTION + 1).unwrap();
    assert_eq!(conn.query_row("SELECT rev FROM chats WHERE id='s'", [], OneValue::read::<u64>).unwrap(), before);
    drop(conn);

    let store = Store::open(&path, &dir.path().join("backups")).unwrap();

    let id = "s".into();
    let crate::store::StoredSession { session: chat, agent_session_id } = store.get_session(&id).unwrap();
    assert!(chat.rev > Rev::new(before));
    check_composer(&chat);
    assert_eq!(chat.agent, AgentKind::Claude);
    assert_eq!(chat.model.as_str(), "sonnet");
    assert_eq!(chat.mode, protocol::fixtures::plan_mode());
    assert_eq!(chat.effort, Effort::High);
    assert_eq!(chat.account_source, Some(AccountSource::Hub));
    assert_eq!(chat.account, Some("a".into()));
    assert!(chat.placed_automatically);
    assert_eq!(agent_session_id, Some("native".into()));
    assert_eq!(chat.agent_opened, Some(true));
    assert_eq!(store.recorded_from_worker(&id).unwrap(), Some((RunId::new(7), 13)));
    assert!(chat.queue_held);
    assert_eq!(chat.queued[0].prompt.text, "review");
    assert_eq!(chat.queued[0].prompt.selection.as_deref(), Some(&protocol::prompt::ModelSelection::execution(&chat)));
    assert_eq!(chat.untaken, Some(vec![Seq::FIRST]));
    let events = store.read_events(&id, Seq::FIRST, 1, u64::MAX, false).unwrap();
    assert_eq!(events[0].seq, chat.last_seq);
    assert!(
        matches!(&events[0].body, protocol::event::EventBody::UserPrompt { prompt, .. } if prompt.text == "go" && prompt.selection.is_none())
    );
    let new = store.get_session(&"new".into()).unwrap();
    check_composer(&new.session);
    assert_eq!(new.session.agent, AgentKind::Codex);
    assert_eq!(new.agent_session_id, Some("reserved".into()));
    assert_eq!(new.session.agent_opened, Some(false));
    assert_eq!(store.list_sessions(&"w".into()).unwrap(), [chat, new.session]);
    store.delete_unused_session(&"new".into()).unwrap().unwrap();
    let db = store.writer.lock();
    assert!(!db.prepare("SELECT 1 FROM chat_execution WHERE chat_id='new'").unwrap().exists([]).unwrap());
    assert!(!db.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
}

#[test]
fn opening_a_conversation_advances_the_chat_revision_but_replacing_its_private_id_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = "s".into();
    let open = |name: &str, run, through| {
        let body = protocol::fixtures::conversation_opened(name.into());
        let change = SessionChange {
            initialized: Some(Initialized { conversation: Some(name.into()) }),
            recorded: Some((run, through)),
            ..SessionChange::default()
        };
        store.append(&id, Some(run), &body, None, None, Some(change)).unwrap();
    };
    let before = store.get_session(&id).unwrap().session.rev;
    open("first", RunId::new(7), 3);
    let opened = store.get_session(&id).unwrap().session;
    assert_eq!(opened.agent_opened, Some(true));
    assert!(opened.rev > before);
    let hub_rev = store.current_rev().unwrap();

    open("new", RunId::new(8), 9);

    let after = store.get_session(&id).unwrap();
    assert_eq!(after.session.rev, opened.rev);
    assert_eq!(store.current_rev().unwrap(), hub_rev);
    assert_eq!(after.agent_session_id, Some("new".into()));
    assert_eq!(store.recorded_from_worker(&id).unwrap(), Some((RunId::new(8), 9)));
}

#[test]
fn a_failed_execution_insert_leaves_the_chat_id_and_request_free_for_a_retry() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut chat = idle_session(1);
    chat.session.id = "another".into();
    let request = "create".into();
    let before = store.current_rev().unwrap();
    let refuse = "CREATE TEMP TRIGGER refuse_execution BEFORE INSERT ON chat_execution
                  BEGIN SELECT RAISE(ABORT, 'execution unavailable'); END";
    store.writer.lock().execute_batch(refuse).unwrap();

    let create = || store.insert_session(&chat, Some(&request));
    assert!(matches!(create(), Err(StoreError::Database(_))));
    assert_eq!(store.current_rev().unwrap(), before);

    store.writer.lock().execute_batch("DROP TRIGGER refuse_execution").unwrap();
    assert!(matches!(create().unwrap(), Made::New(_)));
    assert!(matches!(create().unwrap(), Made::Earlier(_)));
}

#[test]
fn a_failed_rename_rolls_back_the_execution_change_and_its_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = "s".into();
    let before = store.get_session(&id).unwrap().session;
    store
        .writer
        .lock()
        .execute_batch(
            "CREATE TEMP TRIGGER refuse_title BEFORE UPDATE OF title ON chats
         BEGIN SELECT RAISE(ABORT, 'title unavailable'); END",
        )
        .unwrap();
    let change = Settings { effort: Some(Effort::Medium), ..Settings::default() };
    let title = Title::from_first_line("Review").unwrap();

    assert!(matches!(store.set_session_settings(&id, &change, Some(&title)), Err(StoreError::Database(_))));

    assert_eq!(store.get_session(&id).unwrap().session, before);
}
