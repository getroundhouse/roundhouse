use protocol::capability::conversation::HistoryFormat;
use protocol::event::{EventBody, TurnOutcome};
use protocol::fixtures::events::user_prompt;
use protocol::fixtures::{conversation_opened, request_failed, turn_ended};
use protocol::model::AgentKind;
use protocol::model::SessionStatus::{Idle, Interrupted, Running};

use super::earlier::{picked_up, refused};
use super::{change, session};
use crate::store::older::store_from_before;
use crate::store::schema::BEFORE_REPOSITORIES;
use crate::store::tests::{idle_session, store_with_session};
use crate::store::{StatusChange, TurnEdge};

#[test]
fn the_reply_says_how_its_turn_ended_until_the_next_turn_ends() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let before = session(&store).rev;

    change(&store, Running, TurnEdge::Starts);
    let failed = change(&store, Idle, TurnEdge::Ends(Some(TurnOutcome::Error)));

    let ended = session(&store);
    assert_eq!((ended.reply_seq, ended.reply_outcome), (failed.seq, Some(TurnOutcome::Error)));
    assert!(ended.rev > before);
    assert!(ended.turn_failed());
    change(&store, Running, TurnEdge::Starts);
    let started = session(&store);
    assert_eq!(started.reply_outcome, Some(TurnOutcome::Error), "the reply is still the failed turn's");
    assert!(!started.turn_failed(), "but a turn has started since");
    change(&store, Idle, TurnEdge::Ends(None));
    assert_eq!(session(&store).reply_outcome, None, "a turn that ended without saying how");
}

#[test]
fn a_failed_request_can_be_tried_again_until_something_is_sent_or_another_turn_starts() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let append = |body: &EventBody, status, turn| {
        let change = StatusChange { status, turn, background_tasks: None };
        store.append(&"s".into(), None, body, None, None, Some(change.into())).unwrap().event.seq
    };
    let fail = || {
        append(&user_prompt("Fix it"), Running, TurnEdge::Starts);
        let failed = append(&request_failed("limited", None), Running, TurnEdge::Neither);
        append(&request_failed("limited", Some("child")), Running, TurnEdge::Neither);
        assert_eq!(session(&store).retry, None, "the turn is still going");
        append(&refused(), Idle, TurnEdge::Ends(Some(TurnOutcome::Error)));
        assert_eq!(session(&store).retry, Some(failed), "not the subagent's");
    };

    let switched = EventBody::AgentChanged {
        from: AgentKind::Claude,
        to: AgentKind::Codex,
        from_name: "Claude".into(),
        to_name: "Codex".into(),
        history: HistoryFormat::Messages,
    };
    let compact = EventBody::CompactionAsked { client_msg_id: None, keeping: None };
    for sent in [user_prompt("Try Sonnet"), switched, compact] {
        fail();
        let before = session(&store).rev;
        append(&conversation_opened("thread".into()), Idle, TurnEdge::Neither);
        assert!(session(&store).retry.is_some(), "restarting sent nothing");
        store.append(&"s".into(), None, &sent, None, None, None).unwrap();
        let after = session(&store);
        assert_eq!(after.retry, None, "{sent:?}");
        assert!(after.rev > before);
    }

    fail();
    append(&picked_up("build"), Running, TurnEdge::Starts);
    assert_eq!(session(&store).retry, None, "the agent went on by itself");
    let ended = turn_ended(TurnOutcome::Error);
    append(&ended, Idle, TurnEdge::Ends(Some(TurnOutcome::Error)));
    assert_eq!(session(&store).retry, None, "a turn that failed some other way, after one that failed on a request");
}

#[test]
fn migration_clears_only_requested_stops_of_background_work_in_archived_chats() {
    use crate::store::columns::OneValue;
    use crate::store::lock;

    let dir = tempfile::tempdir().unwrap();
    let mode = serde_json::to_string(&idle_session(1).session.mode).unwrap();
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
    let store = store_from_before(dir.path(), BEFORE_REPOSITORIES, &rows);

    let read = |sql: &str| lock(&store.reader).query_row(sql, [], OneValue::read::<String>).unwrap();
    let idle = read("SELECT coalesce(group_concat(id, ',' ORDER BY id), '') FROM chats WHERE status='idle'");
    assert_eq!(idle, "server,unlisted");
    assert_eq!(read("SELECT body FROM events WHERE session_id='server' AND seq=5"), exit);
    for id in ["server", "unlisted"] {
        let chat = store.get_session(&id.into()).unwrap().session;
        assert!(chat.queue_held);
        assert_eq!(chat.reply_outcome, Some(TurnOutcome::Success));
    }
}

#[test]
fn migration_cancels_only_an_unfinished_turn_stopped_on_request_just_before_archive() {
    let dir = tempfile::tempdir().unwrap();
    let mode = serde_json::to_string(&idle_session(1).session.mode).unwrap();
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
    let store = store_from_before(dir.path(), BEFORE_REPOSITORIES, &rows);
    for id in ["second", "approval", "boundary"] {
        let chat = store.get_session(&id.into()).unwrap().session;
        assert_eq!(chat.status, Idle, "{id}");
        assert_eq!(chat.reply_seq, chat.last_seq);
        assert_eq!(chat.reply_outcome, Some(TurnOutcome::Cancelled));
        assert!(chat.queue_held);
    }
    for id in ["earlier", "after", "closed", "live", "crash", "replaced", "idle", "damaged", "dropped", "launch"] {
        let chat = store.get_session(&id.into()).unwrap().session;
        assert_eq!(chat.status, Interrupted, "{id}");
        assert_eq!(chat.reply_outcome, None, "{id}");
    }
}
