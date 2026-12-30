use protocol::capability::settings::{Effort, Settings};
use protocol::event::EventBody;
use protocol::model::{AccountSource, AgentKind, Rev, RunId, Seq, Title};
use protocol::worker::executions::{OpenedConversation, WorkerEvent};

use super::super::before::BEFORE_CHAT_EXECUTION;
use super::super::{migrate_to, open_connection};
use crate::store::tests::{new_chat, store_with_chat};
use crate::store::{Made, OneValue, Schedule, Store, StoreError};

fn check_composer(store: &Store, id: &protocol::model::ChatId) {
    let choice = store.composer(id);
    assert_eq!(choice.selection, store.chat_selection(id).unwrap());
    assert_eq!(choice.origin, protocol::prompt::SelectionOrigin::Unknown);
}

fn check_account(store: &Store, id: &protocol::model::ChatId) {
    let account = crate::store::tests::control_state(store, id).agent.account;
    assert_eq!(account.source, Some(AccountSource::Hub));
    assert_eq!(account.id, Some("a".into()));
    assert!(account.placed_automatically);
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
    let chat = store.chat(&id).unwrap();
    assert!(chat.rev > Rev::new(before));
    check_composer(&store, &id);
    let (selection, mode) = store.chat_settings(&id).unwrap();
    assert_eq!(selection.agent, AgentKind::Claude);
    assert_eq!(selection.model.as_str(), "sonnet");
    assert_eq!(mode, protocol::fixtures::plan_mode());
    assert_eq!(selection.effort, Effort::High);
    check_account(&store, &id);
    let conversation = store.saved_schedule(&id).unwrap().conversation;
    assert_eq!(conversation.id, Some("native".into()));
    assert!(conversation.opened);
    assert!(store.activity(&id).unwrap().held());
    let queued = store.queued(&id).unwrap();
    assert_eq!(queued[0].prompt.text, "review");
    assert_eq!(queued[0].prompt.selection.as_deref(), Some(&selection));
    let events = store.read_events(&id, Seq::FIRST, 2, u64::MAX, false).unwrap();
    assert_eq!(events[1].seq, store.end_of_log(&id).unwrap());
    assert!(matches!(events[1].body, EventBody::PromptUnconfirmed { prompt: Seq::FIRST, withdrawn: false }));
    assert!(
        matches!(&events[0].body, EventBody::UserPrompt { prompt, .. } if prompt.text == "go" && prompt.selection.is_none())
    );
    let new = store.chat(&"new".into()).unwrap();
    check_composer(&store, &new.id);
    let conversation = store.saved_schedule(&new.id).unwrap().conversation;
    assert_eq!(conversation.agent, AgentKind::Codex);
    assert_eq!(conversation.id, Some("reserved".into()));
    assert!(!conversation.opened);
    assert_eq!(store.chats(&"w".into()).unwrap(), [chat, new]);
    store.delete_unused_chat(&"new".into()).unwrap().unwrap();
    let db = store.writer.lock();
    assert!(!db.prepare("SELECT 1 FROM chat_execution WHERE chat_id='new'").unwrap().exists([]).unwrap());
    assert!(!db.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
}

#[test]
fn opening_a_conversation_advances_the_chat_revision_but_replacing_its_private_id_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = "s".into();
    let open = |name: &str| {
        let opened = Box::new(OpenedConversation { id: Some(name.into()), ..OpenedConversation::default() });
        store.hears("s", WorkerEvent::ConversationOpened { run: RunId::new(1), opened });
    };
    store.meets_its_worker("s");
    let before = store.chat(&id).unwrap().rev;
    open("first");
    let opened = store.chat(&id).unwrap();
    assert!(store.saved_schedule(&id).unwrap().conversation.opened);
    assert!(opened.rev > before);
    let hub_rev = store.current_rev().unwrap();

    open("new");

    assert_eq!(store.chat(&id).unwrap().rev, opened.rev);
    assert_eq!(store.current_rev().unwrap(), hub_rev);
    assert_eq!(store.saved_schedule(&id).unwrap().conversation.id, Some("new".into()));
}

#[test]
fn a_failed_execution_insert_leaves_the_chat_id_and_request_free_for_a_retry() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let chat = new_chat("another", "w");
    let request = "create".into();
    let before = store.current_rev().unwrap();
    let refuse = "CREATE TEMP TRIGGER refuse_execution BEFORE INSERT ON chat_execution
                  BEGIN SELECT RAISE(ABORT, 'execution unavailable'); END";
    store.writer.lock().execute_batch(refuse).unwrap();

    let create = || store.create_chat(&chat, crate::store::Creation::Requested(&request));
    assert!(matches!(create(), Err(StoreError::Database(_))));
    assert_eq!(store.current_rev().unwrap(), before);

    store.writer.lock().execute_batch("DROP TRIGGER refuse_execution").unwrap();
    assert!(matches!(create().unwrap().unwrap(), Made::New(_)));
    assert!(matches!(create().unwrap().unwrap(), Made::Earlier(_)));
}

#[test]
fn a_failed_rename_rolls_back_the_execution_change_and_its_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = "s".into();
    let before = store.chat(&id).unwrap();
    let settings = store.chat_settings(&id).unwrap();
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

    let renamed = store.configure(&mut Schedule::new(id.clone()), &change, Some(&title));
    assert!(matches!(renamed, Err(StoreError::Database(_))));

    assert_eq!(store.chat(&id).unwrap(), before);
    assert_eq!(store.chat_settings(&id).unwrap(), settings);
}
