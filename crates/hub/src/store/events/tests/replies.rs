use hub_scheduling::testing::{idle, running, starting};
use protocol::capability::conversation::HistoryFormat;
use protocol::client::reader::Document;
use protocol::client::window::Window;
use protocol::event::{EventBody, TurnOutcome};
use protocol::fixtures::events::user_prompt;
use protocol::fixtures::{conversation_opened, request_failed};
use protocol::model::{AgentKind, Seq};
use protocol::worker::executions::{Execution, Foreground, WorkerEvent};

use crate::store::follows::scripted::{turn_ended, turn_result};
use crate::store::older::with_rows;
use crate::store::schema::{BEFORE_CHAT_SCHEDULING, BEFORE_REPOSITORIES, migrate_to};
use crate::store::tests::store_with_chat;

fn active(turn: u64) -> Execution {
    Execution { foreground: Foreground::Running { turn }, ..running() }
}

#[test]
fn the_reply_says_how_its_turn_ended_until_the_next_turn_ends() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let id = "s".into();
    let before = store.chat(&id).unwrap().rev;
    let now = |execution| store.hears("s", WorkerEvent::ExecutionChanged(Box::new(execution)));

    store.hears("s", turn_ended(TurnOutcome::Error));
    now(idle());
    let ended = store.reply_seq(&id);
    assert_eq!(ended, store.end_of_log(&id).unwrap());
    assert_eq!(store.activity(&id).unwrap().reply, Some(TurnOutcome::Error));
    assert!(store.chat(&id).unwrap().rev > before);
    assert!(store.activity(&id).unwrap().stopped_short());

    now(active(2));
    let started = store.activity(&id).unwrap();
    assert_eq!(store.reply_seq(&id), ended, "the reply is still the failed turn's");
    assert_eq!(started.reply, Some(TurnOutcome::Error));
    assert!(!started.stopped_short(), "but a turn has started since");
    store.hears("s", turn_result(2, TurnOutcome::Success));
    assert_eq!(store.activity(&id).unwrap().reply, Some(TurnOutcome::Success));
}

#[test]
fn a_failed_request_can_be_tried_again_until_something_is_sent_or_another_turn_starts() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let append = |body: &EventBody| store.append(&"s".into(), None, body).unwrap().event.seq;
    let execution = |state| store.hears("s", WorkerEvent::ExecutionChanged(Box::new(state)));
    let document = Document { chat: "s".into(), child: None };
    let retry = || store.subscription_batch(&document, Window::LATEST, Seq::default(), None).unwrap().waiting.retry;
    let fail = |number| {
        execution(active(number));
        let failed = append(&request_failed("limited", None));
        append(&request_failed("limited", Some("child")));
        assert_eq!(retry(), None, "the turn is still going");
        let mut failed_turn = turn_result(number, TurnOutcome::Error);
        let WorkerEvent::TurnEnded { end, .. } = &mut failed_turn else { unreachable!() };
        end.request_failed = true;
        store.hears("s", failed_turn);
        execution(idle());
        assert_eq!(retry(), Some(failed), "not the subagent's");
    };

    let switched = EventBody::AgentChanged {
        from: AgentKind::Claude,
        to: AgentKind::Codex,
        from_name: "Claude".into(),
        to_name: "Codex".into(),
        history: HistoryFormat::Messages,
    };
    let compact = EventBody::CompactionAsked { client_msg_id: None, keeping: None };
    for (number, sent) in (1..).zip([user_prompt("Try Sonnet"), switched, compact]) {
        fail(number);
        execution(starting());
        append(&conversation_opened("thread".into()));
        execution(idle());
        let id = "s".into();
        let before = store.chat(&id).unwrap().rev;
        assert!(retry().is_some(), "restarting sent nothing");
        append(&sent);
        assert_eq!(retry(), None, "{sent:?}");
        assert!(store.chat(&id).unwrap().rev > before);
    }

    fail(4);
    execution(active(5));
    assert_eq!(retry(), None, "the agent went on by itself");
    store.hears("s", turn_result(5, TurnOutcome::Error));
    assert_eq!(retry(), None, "a turn that failed some other way, after one that failed on a request");
}

#[test]
fn migration_clears_only_requested_stops_of_background_work_in_archived_chats() {
    use crate::store::columns::OneValue;

    let dir = tempfile::tempdir().unwrap();
    let mode = serde_json::to_string(&protocol::fixtures::full_access()).unwrap();
    let exit = r#"{"type":"agent_exited","reason":"requested","code":0,"stderr_tail":[]}"#;
    let rows = format!(
        r#"
        UPDATE workspaces SET status='archived', archived_at_ms=100 WHERE id='w';
        INSERT INTO workspaces (id,repo_id,name,branch,status,provider,instance_id,created_at_ms)
            VALUES ('live','r','oak','oak','ready','local','live',0);
        WITH chats(id) AS (VALUES ('server'),('unlisted'),('live'),('closed'),('failed'),('newer'),
                                  ('prompt'),('running'),('crash'),('other_run'),('empty'),('damaged'))
        INSERT INTO sessions (id,workspace_id,agent,model,mode,effort,status,created_at_ms,updated_at_ms,
                              last_seq,reply_seq,reply_outcome,turn_started_at_ms,queue_held,closed_at_ms)
            SELECT id, iif(id='live','live','w'), 'claude','sonnet','{mode}','high','interrupted',0,5,
                   5,3,iif(id='failed','error','success'),iif(id='newer',4,1),1,iif(id='closed',6,NULL) FROM chats;
        INSERT INTO events (session_id,seq,ts_ms,kind,place,run,body)
            SELECT id,1,1,'agent_tasks',1,1,'{{"type":"agent_tasks","tasks":[{{"id":"server","kind":"command"}}]}}'
                FROM sessions
            UNION ALL SELECT id,2,2,'agent_tasks',2,1,'{{"type":"agent_tasks","tasks":[]}}'
                FROM sessions WHERE id='empty'
            UNION ALL SELECT id,3,3,'turn_ended',3,1,json_object('type','turn_ended','outcome',reply_outcome,
                'started_at_ms',1) FROM sessions
            UNION ALL SELECT id,4,4,'agent_state',4,1,json_object('type','agent_state','state',
                iif(id='running','running','idle')) FROM sessions WHERE id NOT IN ('unlisted','prompt')
            UNION ALL SELECT 'unlisted',4,4,'agent_tasks',4,1,'{{"type":"agent_tasks","tasks":[]}}'
            UNION ALL SELECT 'prompt',4,4,'user_prompt',4,NULL,'{{"type":"user_prompt","text":"Again"}}'
            UNION ALL SELECT id,5,5,'agent_exited',5,iif(id='other_run',2,1),
                CASE id WHEN 'crash' THEN '{{"type":"agent_exited","reason":"unexpected"}}'
                        WHEN 'damaged' THEN 'not json' ELSE '{exit}' END FROM sessions;
        "#
    );
    let mut db = with_rows(dir.path(), BEFORE_REPOSITORIES, &rows);
    migrate_to(&mut db, None, BEFORE_CHAT_SCHEDULING).unwrap();

    let read = |sql: &str| db.query_row(sql, [], OneValue::read::<String>).unwrap();
    let idle = read("SELECT coalesce(group_concat(id, ',' ORDER BY id), '') FROM chats WHERE status='idle'");
    assert_eq!(idle, "server,unlisted");
    assert_eq!(read("SELECT body FROM events WHERE session_id='server' AND seq=5"), exit);
    let kept = "SELECT count(*) FROM chats WHERE status='idle' AND reply_outcome='success'";
    assert_eq!(db.query_row(kept, [], OneValue::read::<i64>).unwrap(), 2);
}

#[test]
fn migration_cancels_only_an_unfinished_turn_stopped_on_request_just_before_archive() {
    let dir = tempfile::tempdir().unwrap();
    let mode = serde_json::to_string(&protocol::fixtures::full_access()).unwrap();
    let rows = format!(
        r#"
        UPDATE workspaces SET status='archived', archived_at_ms=2000 WHERE id='w';
        INSERT INTO workspaces (id,repo_id,name,branch,status,provider,instance_id,created_at_ms)
            VALUES ('live','r','oak','oak','ready','local','live',0);
        WITH chats(id) AS (VALUES ('second'),('approval'),('boundary'),('earlier'),('after'),('closed'),
                                  ('live'),('crash'),('replaced'),('idle'),('damaged'),('dropped'),('launch'))
        INSERT INTO sessions (id,workspace_id,agent,model,mode,effort,status,created_at_ms,updated_at_ms,
                              last_seq,reply_seq,reply_outcome,turn_started_at_ms,queue_held,closed_at_ms)
            SELECT id,iif(id='live','live','w'),'claude','sonnet','{mode}','high','interrupted',0,1000,
                   4,iif(id='second',1,0),iif(id='second','success',NULL),100,1,iif(id='closed',900,NULL) FROM chats;
        INSERT INTO events (session_id,seq,ts_ms,kind,place,run,body)
            SELECT 'second',1,50,'turn_ended',1,1,'{{"type":"turn_ended","outcome":"success","started_at_ms":1}}'
            UNION ALL SELECT 'second',2,100,'user_prompt',2,NULL,'{{"type":"user_prompt","text":"Again"}}'
            UNION ALL SELECT 'launch',2,100,'agent_init',2,1,'{{"type":"agent_init","launch_only":true}}'
            UNION ALL SELECT 'boundary',2,100,'agent_init',2,1,'{{"type":"agent_init"}}'
            UNION ALL SELECT id,2,100,'agent_state',2,1,'{{"type":"agent_state","state":"running"}}'
                FROM sessions WHERE id NOT IN ('second','launch','boundary')
            UNION ALL SELECT 'second',3,102,'prompt_taken',3,1,'{{"type":"prompt_taken","prompt":2}}'
            UNION ALL SELECT 'approval',3,102,'approval_requested',3,1,'{{"type":"approval_requested"}}'
            UNION ALL SELECT 'idle',3,102,'agent_state',3,1,'{{"type":"agent_state","state":"idle"}}'
            UNION ALL SELECT 'dropped',3,102,'prompt_dropped',3,1,'{{"type":"prompt_dropped","prompt":2}}'
            UNION ALL SELECT id,4,CASE id WHEN 'earlier' THEN 999 WHEN 'after' THEN 2001
                                          WHEN 'boundary' THEN 1000 ELSE 1750 END,
                'agent_exited',4,iif(id='replaced',2,1),
                CASE id WHEN 'crash' THEN '{{"type":"agent_exited","reason":"unexpected"}}'
                        WHEN 'damaged' THEN 'not json' ELSE '{{"type":"agent_exited","reason":"requested"}}' END
                FROM sessions;
        "#
    );
    let mut db = with_rows(dir.path(), BEFORE_REPOSITORIES, &rows);
    migrate_to(&mut db, None, BEFORE_CHAT_SCHEDULING).unwrap();
    let changed = "SELECT group_concat(id, ',' ORDER BY id) FROM chats
        WHERE status='idle' AND reply_seq=last_seq AND reply_outcome='cancelled'";
    assert_eq!(db.query_row(changed, [], crate::store::OneValue::read::<String>).unwrap(), "approval,boundary,second");
    let other = "SELECT 1 FROM chats WHERE id NOT IN ('approval','boundary','second')
        AND (status <> 'interrupted' OR reply_outcome IS NOT NULL)";
    assert!(!db.prepare(other).unwrap().exists([]).unwrap());
}
