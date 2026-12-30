use std::path::Path;

use protocol::event::{ChatEvent, EventBody, ExitReason};
use protocol::model::{Seq, SetupStatus, WorkspaceStatus};
use protocol::worker::executions::{Intent, PromptFailure};
use rusqlite::Connection;

use super::super::before::BEFORE_CHAT_SCHEDULING;
use super::super::{migrate_to, open_connection};
use crate::lifecycle::Phase;
use crate::scheduling::{Attempt, Disposition, Ending, Failure, ScheduleControl};
use crate::store::{OneValue, Store};

fn older(path: &Path) -> Connection {
    let mut conn = open_connection(path).unwrap();
    migrate_to(&mut conn, None, BEFORE_CHAT_SCHEDULING).unwrap();
    conn.execute_batch(
        "INSERT INTO projects (id,name,created_at_ms) VALUES ('p','site',0);
         INSERT INTO repositories (id,project_id,position,name,path) VALUES ('r','p',0,'web','/web');",
    )
    .unwrap();
    add_workspace(&conn, "w", "ready");
    conn
}

fn add_workspace(conn: &Connection, id: &str, status: &str) {
    conn.execute(
        "INSERT INTO workspaces (id,project_id,repository_id,name,branch,status,provider,instance_id,created_at_ms)
             VALUES (?1,'p','r',?1,?1,?2,'local',?1,0)",
        [id, status],
    )
    .unwrap();
}

fn add_chat(conn: &Connection, workspace: &str, id: &str, queued: &str) {
    conn.execute(
        "INSERT INTO chats (id,workspace_id,status,created_at_ms,updated_at_ms,queued) VALUES (?,?,'idle',0,0,?)",
        [id, workspace, queued],
    )
    .unwrap();
    let mode = serde_json::to_string(&protocol::fixtures::plan_mode()).unwrap();
    conn.execute(
        "INSERT INTO chat_execution (chat_id,agent,model,mode,effort,agent_capabilities)
             VALUES (?,'claude','sonnet',?,'high','{}')",
        [id, &mode],
    )
    .unwrap();
}

fn add_event(conn: &Connection, chat: &str, seq: u32, kind: &str, body: &str) {
    conn.execute(
        "INSERT INTO events (session_id,seq,place,ts_ms,kind,body) VALUES (?1,?2,?2,0,?3,?4)",
        (chat, seq, kind, body),
    )
    .unwrap();
    conn.execute("UPDATE chats SET last_seq = ? WHERE id = ?", (seq, chat)).unwrap();
}

fn upgraded(conn: Connection, dir: &Path) -> Store {
    drop(conn);
    Store::open(&dir.join("hub.db"), &dir.join("backups")).unwrap()
}

fn log(store: &Store, chat: &str) -> Vec<ChatEvent> {
    store.read_events(&chat.into(), Seq::FIRST, 100, u64::MAX, false).unwrap()
}

const INTERRUPTED: ScheduleControl = ScheduleControl::Failed { why: Failure::Interrupted };

const LATER: &str = r#"[{"client_msg_id":"later","text":"review"}]"#;

#[test]
fn only_a_chat_with_nothing_cut_off_or_held_goes_on_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let conn = older(&dir.path().join("hub.db"));
    let goal = |action| format!(r#"{{"type":"goal_resolved","blocked":1,"resolution":{{"action":"{action}"}}}}"#);
    let blocked = ("goal_blocked", r#"{"type":"goal_blocked"}"#.to_owned());
    let chats = [
        ("idle", "queue_held = 0", vec![], ScheduleControl::Active),
        ("held", "queue_held = 1", vec![], ScheduleControl::Stopped),
        ("working", "status = 'running'", vec![], INTERRUPTED),
        ("in the background", "status = 'background'", vec![], INTERRUPTED),
        ("interrupted", "status = 'interrupted'", vec![], INTERRUPTED),
        ("from a newer build", "status = 'dreaming'", vec![], INTERRUPTED),
        ("tasks left", r#"background_tasks = '[{"id":"t"}]'"#, vec![], ScheduleControl::Stopped),
        ("closed", "closed_at_ms = 5", vec![], ScheduleControl::Stopped),
        ("blocked", "queue_held = 0", vec![blocked.clone()], ScheduleControl::Stopped),
        (
            "resumed",
            "queue_held = 0",
            vec![blocked.clone(), ("goal_resolved", goal("resumed"))],
            ScheduleControl::Stopped,
        ),
        ("cleared", "queue_held = 0", vec![blocked, ("goal_resolved", goal("cleared"))], ScheduleControl::Active),
    ];
    for (id, change, goals, _) in &chats {
        add_chat(&conn, "w", id, LATER);
        for (seq, (kind, body)) in (1..).zip(goals) {
            add_event(&conn, id, seq, kind, body);
        }
        let follow = "INSERT INTO follows (id,session_id,workspace_id,number,until,started_at_ms,told_by)
            VALUES (?1,?1,'w',7,'merged',0,'queue')";
        conn.execute(follow, [id]).unwrap();
        conn.execute(&format!("UPDATE chats SET {change} WHERE id = ?"), [id]).unwrap();
    }
    add_chat(&conn, "w", "waiting on a task", "[]");
    conn.execute_batch(
        r#"INSERT INTO archives_after_turn (workspace_id,session_id) VALUES ('w','working');
           INSERT INTO follows (id,session_id,workspace_id,number,until,started_at_ms,told_by)
               VALUES ('task','waiting on a task','w',7,'merged',0,'task');
           INSERT INTO rpc_operations (id,input,result,completed_at_ms)
               VALUES (x'01',x'01','{"unconfirmed":"stop_after_close"}',0), (x'02',x'02','"draft"',0);"#,
    )
    .unwrap();

    let store = upgraded(conn, dir.path());

    for (id, _, _, control) in chats {
        let saved = store.saved_schedule(&id.into()).unwrap();
        assert_eq!(saved.control, control, "{id}");
        let queued: Vec<_> = saved.queue.iter().map(|p| (p.id.as_str(), p.intent, &p.disposition)).collect();
        assert_eq!(queued, [("later", Intent::SeparateTurn, &Disposition::Queued)], "{id}");
        assert_eq!(store.open_follows(&id.into()).unwrap().is_empty(), control != ScheduleControl::Active, "{id}");
    }
    let count = |sql| store.writer.lock().query_row(sql, [], OneValue::read::<i64>).unwrap();
    assert_eq!(count("SELECT count(*) FROM archives_after_turn"), 0);
    assert_eq!(count("SELECT count(*) FROM rpc_operations"), 1);
    let waited = "waiting on a task".into();
    assert_eq!(store.saved_schedule(&waited).unwrap().control, ScheduleControl::Active);
    assert!(store.open_follows(&waited).unwrap().is_empty());
    assert!(matches!(&log(&store, "waiting on a task")[..],
        [ChatEvent { body: EventBody::Notice { message, .. }, .. }] if message.contains("#7")));
}

/// Waiting for an approval, with a steer its agent never confirmed, and a queue of everything the old one could hold.
fn add_interrupted(conn: &Connection) {
    let file = r#"{"id":"f","name":"build.log","media_type":"text/plain","size_bytes":3}"#;
    let queue = format!(
        r#"[{{"client_msg_id":"start:f1","text":"brief","from":{{"from":"session","session":"other"}},
              "intent":{{"origin":"chat","delivery":"steer"}},"attachments":[{file}]}},
            {{"client_msg_id":"edited","text":"review","attachments":[{file}],"from":{{"from":"session","session":"other"}},
              "intent":{{"origin":"person","delivery":"queue"}}}},
            {{"client_msg_id":"old chat message","text":"look","from":{{"from":"session","session":"other"}}}},
            {{"client_msg_id":"compact","text":"/compact the API","compaction":{{"keeping":"the API"}}}}]"#
    );
    add_chat(conn, "w", "s", &queue);
    add_event(conn, "s", 1, "user_prompt", r#"{"type":"user_prompt","text":"go"}"#);
    add_event(conn, "s", 2, "prompt_taken", r#"{"type":"prompt_taken","prompt":1}"#);
    add_event(conn, "s", 3, "user_prompt", r#"{"type":"user_prompt","text":"steer"}"#);
    add_chat(conn, "w", "other", "[]");
    conn.execute_batch(
        r#"UPDATE chats SET status = 'waiting_approval', untaken = '[3]',
               open_approvals = '[{"seq":2,"approval_id":"a"}]' WHERE id = 's';
           INSERT INTO attachments (session_id,id,name,media_type,size_bytes,created_at_ms,by_client)
               VALUES ('s','f','build.log','text/plain',3,0,1);
           INSERT INTO follows (id,session_id,workspace_id,number,until,started_at_ms,kind,followed)
               VALUES ('f1','other','w',0,'prompt_taken',0,'start','w');"#,
    )
    .unwrap();
}

#[test]
fn an_interrupted_chat_keeps_its_history_and_queue_and_resends_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let conn = older(&dir.path().join("hub.db"));
    add_interrupted(&conn);

    let store = upgraded(conn, dir.path());

    let id = "s".into();
    let saved = store.saved_schedule(&id).unwrap();
    assert_eq!((&saved.control, saved.handoff.as_ref()), (&INTERRUPTED, None));
    let queued: Vec<_> =
        saved.queue.iter().map(|p| (p.id.as_str(), p.prompt.text.as_str(), p.prompt.files.len())).collect();
    assert_eq!(queued, [("edited", "review", 1), ("compact", "/compact the API", 0)]);
    assert!(saved.queue.iter().all(|p| p.prompt.selection.is_some()));
    assert!(saved.queue.iter().all(|p| p.device.is_none()));
    crate::store::tests::with_scan(|scan| {
        let page = store.prompt_queue(scan, &id, None).unwrap();
        let [edited, compact] = &page.rows[..] else { panic!("expected the two recovered prompts") };
        assert_eq!(edited.file_name.as_deref(), Some("build.log"));
        assert_eq!(edited.revision, 0);
        let full = store.read_queued(scan, &id, &edited.client_msg_id, edited.revision).unwrap();
        assert_eq!(full.prompt, saved.queue[0].prompt);
        assert_eq!(full.from, saved.queue[0].from);
        assert_eq!(compact.compaction, saved.queue[1].compaction);
    });
    let steer = store.scheduled_prompt(&id, &"logged:3".into()).unwrap();
    assert_eq!(steer.device, None);
    assert_eq!(store.prompt_device(&id, Seq::new(3)).unwrap(), None);
    assert_eq!(steer.logged, Some(Seq::new(3)));
    assert!(!steer.has_contents);
    assert!(matches!(steer.disposition, Disposition::Ended { how: Ending::Failed(PromptFailure::Unconfirmed(_)) }));
    let withdrawn = Disposition::Ended { how: Ending::Withdrawn(Attempt::NotDelivered) };
    for message in ["start:f1", "old chat message"] {
        assert_eq!(store.scheduled_prompt(&id, &message.into()).unwrap().disposition, withdrawn, "{message}");
    }

    let events = log(&store, "s");
    assert_eq!(events.iter().map(|e| e.seq).collect::<Vec<_>>(), (1..=9).map(Seq::new).collect::<Vec<_>>());
    assert!(matches!(&events[2].body, EventBody::UserPrompt { prompt, .. } if prompt.text == "steer"));
    let resolved = &events[3].body;
    assert!(
        matches!(resolved, EventBody::ApprovalResolved { approval_id, decision: None, .. } if approval_id.as_str() == "a")
    );
    assert!(matches!(&events[4].body, EventBody::AgentExited { reason: ExitReason::HubRestart, .. }));
    for (sent, text) in [(5, "brief"), (7, "look")] {
        assert!(matches!(&events[sent].body, EventBody::UserPrompt { prompt, .. } if prompt.text == text));
        assert!(matches!(&events[sent + 1].body, EventBody::PromptDropped { prompt } if *prompt == events[sent].seq));
    }
    assert!(store.open_approvals(&id).unwrap().is_empty());
    assert_eq!(store.attachments(&id, &["f".into()]).unwrap().len(), 1);
    let read = |sql| store.writer.lock().query_row(sql, [], OneValue::read::<String>).unwrap();
    assert_eq!(read("SELECT compaction FROM scheduled_prompts WHERE id = 'compact'"), r#"{"keeping":"the API"}"#);
    assert_eq!(read("SELECT ended FROM follows WHERE id = 'f1'"), "prompt_not_taken");
    let origins = "SELECT group_concat(origin, ' ' ORDER BY position) FROM scheduled_prompts WHERE session_id = 's'";
    assert_eq!(read(origins), "person chat person chat person");
    let other = "other".into();
    assert_eq!(store.saved_schedule(&other).unwrap().control, ScheduleControl::Active);
    assert!(store.saved_schedule(&other).unwrap().queue.is_empty(), "the chat that asked isn't told");
}

#[test]
fn an_answer_never_delivered_can_be_given_again() {
    let dir = tempfile::tempdir().unwrap();
    let conn = older(&dir.path().join("hub.db"));
    let queue = r#"[{"client_msg_id":"reply","text":"Blue","intent":{"origin":"hub","delivery":"steer"},
          "from":{"from":"question_reply","question_id":"q","asked":1,"asked_at":1,"reply":{"answers":[]}}},
        {"client_msg_id":"answer","text":"Approved","from":{"from":"proposal_response","proposal":"plan","revision":1}}]"#;
    add_chat(&conn, "w", "s", queue);
    add_event(&conn, "s", 1, "question_asked", r#"{"type":"question_asked","question_id":"q","questions":[]}"#);
    conn.execute_batch(
        "INSERT INTO chat_questions (session_id,question_id,asked) VALUES ('s','q',1);
         INSERT INTO proposals (id,workspace_id,session_id,ask_key,created_at_ms) VALUES ('plan','w','s','k',0);
         INSERT INTO proposal_revisions (proposal_id,number,proposed,made_at_ms,response,response_request)
             VALUES ('plan',1,'{}',0,'{}','r');",
    )
    .unwrap();

    let store = upgraded(conn, dir.path());

    assert!(store.saved_schedule(&"s".into()).unwrap().queue.is_empty());
    let read = |sql| store.writer.lock().query_row(sql, [], OneValue::read::<String>).unwrap();
    assert_eq!(read("SELECT format('%d %d %s', replied, dropped, draft) FROM chat_questions"), "2 1 []");
    assert_eq!(read("SELECT undelivered_response FROM proposal_revisions"), "{}");
    assert_eq!(read("SELECT quote(response) || quote(response_request) FROM proposal_revisions"), "NULLNULL");
    assert_eq!(read("SELECT group_concat(origin, ' ') FROM scheduled_prompts"), "hub hub");
}

#[test]
fn an_unfinished_archive_or_restore_can_only_look_and_a_setup_cut_off_holds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let conn = older(&dir.path().join("hub.db"));
    for status in ["archiving", "restoring", "archived"] {
        add_workspace(&conn, status, status);
        add_chat(&conn, status, status, LATER);
    }
    add_workspace(&conn, "setup", "ready");
    conn.execute("UPDATE workspaces SET setup = '{\"state\":\"running\"}' WHERE id = 'setup'", []).unwrap();
    for id in ["waiting", "untaken"] {
        add_chat(&conn, "setup", id, LATER);
    }
    add_event(&conn, "untaken", 1, "user_prompt", r#"{"type":"user_prompt","text":"go"}"#);
    conn.execute("UPDATE chats SET untaken = '[1]' WHERE id = 'untaken'", []).unwrap();

    let store = upgraded(conn, dir.path());

    for (id, status, phase) in [
        ("archiving", WorkspaceStatus::Archiving, Some(Phase::Removing)),
        ("restoring", WorkspaceStatus::Restoring, Some(Phase::Restoring)),
        ("archived", WorkspaceStatus::Archived, None),
    ] {
        let view = store.lifecycle(&id.into()).unwrap();
        assert_eq!((view.status, view.action().map(|a| (a.phase, a.confirmed))), (status, phase.map(|p| (p, false))));
        let saved = store.saved_schedule(&id.into()).unwrap();
        assert_eq!((saved.control, saved.queue.len()), (ScheduleControl::Stopped, 1), "{id}");
    }
    let setup = store.lifecycle(&"setup".into()).unwrap();
    assert_eq!((setup.setup, setup.setup_attempt()), (SetupStatus::Failed { code: None }, None));
    for (id, next) in [("waiting", Some("later")), ("untaken", None)] {
        let saved = store.saved_schedule(&id.into()).unwrap();
        assert_eq!((saved.hold, saved.next_in_line().map(|prompt| prompt.id.as_str())), (None, next), "{id}");
        assert_eq!(saved.queue.len(), 1, "{id}");
    }
}

#[test]
fn an_upgrade_keeps_the_end_even_if_the_worker_hadnt_reported_idle() {
    use protocol::worker::executions::{Foreground, Input};

    let dir = tempfile::tempdir().unwrap();
    let mut conn = older(&dir.path().join("hub.db"));
    for id in ["turn", "run", "working"] {
        add_chat(&conn, "w", id, "[]");
    }
    migrate_to(&mut conn, None, super::super::before::BEFORE_EXECUTION_ENDS).unwrap();
    let running = hub_scheduling::testing::running();
    let mut old = serde_json::to_value(&running).unwrap();
    old["foreground"]["turn"] = "native-id".into();
    let execution = old.to_string();
    conn.execute_batch("UPDATE chats SET status = 'running'").unwrap();
    conn.execute(
        r#"INSERT INTO scheduled_sessions (session_id, control, execution, ended)
           SELECT id, '{"state":"active"}', ?, CASE WHEN id <> 'working' THEN json_quote(id) END FROM chats"#,
        [execution],
    )
    .unwrap();

    let store = upgraded(conn, dir.path());
    let work = |id: &str| store.saved_schedule(&id.into()).unwrap().execution.unwrap();
    let turn = work("turn");
    assert_eq!(turn.run, running.run);
    assert_eq!((turn.foreground, turn.input), (Foreground::Idle, Input::Unavailable));
    let exit = work("run");
    assert_eq!(exit.run, None);
    assert_eq!((exit.foreground, exit.input), (Foreground::Terminating { turn: None }, Input::Unavailable));
    assert!(store.unfinished_chats(None).unwrap().contains(&"run".into()));
    let working = work("working");
    assert_eq!(working.foreground, Foreground::Running { turn: 0 });
    assert_eq!(working.run, running.run);
}

#[test]
fn upgrading_keeps_the_prompts_a_worker_can_still_answer_for() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = older(&dir.path().join("hub.db"));
    add_chat(&conn, "w", "s", "[]");
    migrate_to(&mut conn, None, super::super::before::BEFORE_EXECUTION_ENDS).unwrap();
    for (seq, id, disposition) in [
        (1, "taken", Disposition::Delivered),
        (3, "waiting", Disposition::Pending),
        (4, "stopping", Disposition::Ended { how: Ending::Withdrawn(Attempt::Unknown) }),
    ] {
        let body = format!(r#"{{"type":"user_prompt","text":"{id}"}}"#);
        add_event(&conn, "s", seq, "user_prompt", &body);
        if seq == 1 {
            add_event(&conn, "s", 2, "prompt_taken", r#"{"type":"prompt_taken","prompt":1}"#);
        }
        conn.execute(
            r#"INSERT INTO scheduled_prompts(session_id,id,position,prompt,source,origin,intent,disposition,logged)
               VALUES ('s',?1,?2,json_object('text',?1),'{"from":"person"}','person','immediate',?3,?2)"#,
            (id, seq, serde_json::to_string(&disposition).unwrap()),
        )
        .unwrap();
    }
    conn.execute("UPDATE chats SET untaken = '[3,4]'", []).unwrap();
    let store = upgraded(conn, dir.path());
    let chat = "s".into();
    let receipt = |id: &str| store.scheduled_prompt(&chat, &id.into()).unwrap();
    assert!(!receipt("taken").has_contents);
    assert!(receipt("waiting").has_contents);
    assert!(receipt("stopping").has_contents);
    assert_eq!(store.history_through(&chat, None).unwrap().len(), 1);
    assert_eq!(store.submitted(&chat, &"taken".into()).unwrap().unwrap().at, Some(Seq::new(1)));
    assert_eq!(log(&store, "s").len(), 4);
}
