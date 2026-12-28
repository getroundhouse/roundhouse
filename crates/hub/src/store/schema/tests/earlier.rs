use std::path::Path;

use protocol::client::reader::Document;
use protocol::client::window::Window;
use protocol::event::{EventBody, TurnOutcome};
use protocol::fixtures::events::{taken, text, user_prompt};
use protocol::fixtures::{full_access, plan_mode, request_failed, turn_ended, turn_init};
use protocol::model::{Seq, SessionId};
use rusqlite::{Connection, params};

use super::super::before::BEFORE_EARLIER_FACTS;
use super::super::{migrate_to, open_connection};
use crate::store::events::backfill::rebuild;
use crate::store::events::tests::earlier::{again, picked_up, refused};
use crate::store::tests::store_with_session;
use crate::store::{Store, StoreError};

pub(super) fn older_chat(path: &Path, before: usize, events: usize) -> Result<Connection, StoreError> {
    let mut db = open_connection(path)?;
    migrate_to(&mut db, None, before)?;
    db.execute_batch(&format!(
        "INSERT INTO projects (id,name,created_at_ms) VALUES ('p','site',0);
         INSERT INTO repositories (id,project_id,position,name,path) VALUES ('r','p',0,'web','/web');
         INSERT INTO workspaces (id,project_id,repository_id,name,branch,status,provider,instance_id,created_at_ms)
             VALUES ('w','p','r','ash','ash','ready','local','w',0);
         INSERT INTO chats (id,workspace_id,status,created_at_ms,updated_at_ms,last_seq)
             VALUES ('s','w','idle',0,0,{events});
         INSERT INTO chat_execution (chat_id,agent,model,mode,effort) VALUES ('s','claude','sonnet','{}','high');",
        serde_json::to_string(&plan_mode())?
    ))?;
    Ok(db)
}

pub(super) fn record(tx: &rusqlite::Transaction<'_>, bodies: &[EventBody], at: Option<i64>) -> Result<(), StoreError> {
    for (seq, body) in (1..).zip(bodies) {
        tx.execute(
            "INSERT INTO events(session_id,seq,place,kind,body,ts_ms) VALUES ('s',?1,?1,?2,?3,?4)",
            params![seq, body.kind(), serde_json::to_string(body)?, at.unwrap_or(seq)],
        )?;
    }
    rebuild(tx, &"s".into())
}

#[test]
fn an_upgrade_says_of_older_events_what_it_would_say_as_it_recorded_them() -> Result<(), StoreError> {
    let bodies = [
        turn_init(Some(plan_mode())),
        EventBody::AgentMode { mode: full_access(), from: None },
        user_prompt("Build it"),
        text("m1", "On it."),
        turn_ended(TurnOutcome::Success),
        picked_up("build"),
        request_failed("limited", None),
        refused(),
        picked_up("links"),
        turn_ended(TurnOutcome::Success),
        picked_up("tests"),
        again(7, 2),
        refused(),
        taken(Seq::new(3)),
    ];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("older.db");
    let chat = SessionId::from("s");
    let live = store_with_session(dir.path());
    live.seed_events(&chat, &(1..).zip(bodies.iter().cloned()).collect::<Vec<_>>())?;
    {
        let mut db = older_chat(&path, BEFORE_EARLIER_FACTS, bodies.len())?;
        db.execute_batch("INSERT INTO replies_heard (session_id,message,ending) VALUES ('s','m1','{}');")?;
        let tx = db.transaction()?;
        record(&tx, &bodies, None)?;
        // As the build before this one left them.
        tx.execute_batch(
            "DELETE FROM transcript_sources WHERE role='said_in' AND source_member>0;
             UPDATE transcript_sources SET role='repeat' WHERE role='said_in';
             UPDATE transcript_items SET context_only=0 WHERE seq=1;",
        )?;
        tx.commit()?;
    }

    let upgraded = Store::open(&path, &dir.path().join("backups"))?;

    let doc = Document { chat, child: None };
    let items = |store: &Store| store.subscription_batch(&doc, Window::LATEST, Seq::default(), None).unwrap().items;
    let (now, older) = (items(&live), items(&upgraded));
    assert_eq!(now.iter().filter(|item| item.said_in.is_some()).count(), 5);
    assert_eq!(older, now);
    Ok(())
}

#[test]
fn an_upgrade_finds_the_words_older_reports_repeat() -> Result<(), StoreError> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("older.db");
    {
        let db = older_chat(&path, BEFORE_EARLIER_FACTS, 2)?;
        for (seq, id, words) in [(1, "m1", "Looking."), (2, "m2", "They're in tests/.")] {
            db.execute(
                "INSERT INTO events(session_id,seq,place,kind,body,ts_ms,subagent)
                 VALUES ('s',?1,?1,'assistant',?2,?1,'agent')",
                params![seq, serde_json::to_string(&text(id, words))?],
            )?;
        }
        db.execute_batch(
            "INSERT INTO subagents(session_id,call,id,status,started_at_ms,report)
                 VALUES ('s','call','agent','finished',0,'They''re in tests/.'), ('s','other','other','working',0,NULL);",
        )?;
    }

    let upgraded = Store::open(&path, &dir.path().join("backups"))?;

    let repeats = |id: &str| upgraded.get_subagent(&"s".into(), &id.into()).unwrap().unwrap().report_repeats;
    assert_eq!((repeats("agent"), repeats("other")), (vec![Seq::new(2)], Vec::new()));
    Ok(())
}
