use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use protocol::capability::calls::output::Ended;
use protocol::capability::conversation::HistoryItem;
use protocol::client::reader::Matches;
use protocol::event::EventBody;
use protocol::fixtures::events::{command, taken, text, typed_result, user_prompt};
use protocol::fixtures::{self, command_output};
use protocol::model::{Seq, SessionId};

use crate::store::tests::{open_in, store_with_session};
use crate::store::{OneValue, Places, StoreError};

fn result(output: &str) -> EventBody {
    typed_result("c", command_output(output, Some(0), Ended::Exited), false)
}

#[test]
fn a_fold_and_a_passage_across_chunks_need_only_the_short_body_and_the_requested_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = SessionId::from("s");
    let start = "a".repeat(95);
    let output = format!("{start}🌱{}🌱tailtoken", "b".repeat(65535 - 99));
    let mut body = result(&output);
    let EventBody::AgentUser { blocks, .. } = &mut body else { unreachable!() };
    blocks.push(fixtures::typed_result("d", command_output(&"c".repeat(4097), None, Ended::Stopped), true));
    let event = store.append(&id, None, &body, Some("raw🌱"), None, None).unwrap().event;
    let next = store.append(&id, None, &text("m", "next"), None, None, None).unwrap().event;

    let conn = store.reader.lock();
    let short: String = conn.query_row("SELECT body FROM events WHERE seq=1", [], OneValue::read).unwrap();
    assert!(short.len() < 1024);
    assert!(serde_json::from_str::<EventBody>(&short).is_err());
    let json: serde_json::Value = serde_json::from_str(&short).unwrap();
    assert_eq!(
        json["blocks"][0]["output"]["output"],
        serde_json::json!({"preview":start,"chunked_bytes":output.len()})
    );
    let mut stmt = conn
        .prepare(
            "SELECT CASE chunk WHEN 0 THEN substr(data,65536,1) ELSE substr(data,1,3) END
         FROM command_output WHERE session_id='s' AND result_seq=1 AND member=0 AND chunk BETWEEN 0 AND 1
         ORDER BY chunk",
        )
        .unwrap();
    let pieces = stmt.query_map([], OneValue::read::<Vec<u8>>).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(pieces.concat(), "🌱".as_bytes());
    drop(stmt);
    drop(conn);
    drop(store);

    let store = open_in(dir.path());
    let found = crate::store::find::page(&store, None, "tailtoken").unwrap();
    let Matches::Found { hits, .. } = found else { panic!("{found:?}") };
    let [hit] = &hits[..] else { panic!("{hits:?}") };
    assert_eq!((hit.order.id.seq, hit.order.id.member), (event.seq, 0));
    let size = serde_json::to_vec(&body).unwrap().len() as u64;
    for raw in [true, false] {
        let mut expected = event.clone();
        if raw {
            expected.raw = Some("raw🌱".into());
        }
        let bytes = size + expected.raw.as_ref().map_or(0, |s| s.len() as u64);
        for (limit, want) in [(bytes, vec![expected.clone()]), (bytes + 1, vec![expected, next.clone()])] {
            let page = Places { subagent: None, from: event.place, through: None };
            assert_eq!(store.read_events(&id, event.seq, 2, limit, raw).unwrap(), want);
            assert_eq!(store.read_places(&id, page, 2, limit, raw).unwrap().0, want);
        }
    }
}

#[test]
fn a_chunk_failure_rolls_back_the_append_and_missing_output_fails_full_reads() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = SessionId::from("s");
    let body = result(&"a".repeat(131_073));
    let count =
        || store.reader.lock().query_row("SELECT count(*) FROM command_output", [], OneValue::read::<usize>).unwrap();
    store
        .writer
        .lock()
        .execute_batch(
            "CREATE TRIGGER fail BEFORE INSERT ON command_output WHEN NEW.chunk=1
             BEGIN SELECT raise(ABORT,'failed'); END;",
        )
        .unwrap();
    assert!(matches!(store.append(&id, None, &body, None, None, None), Err(StoreError::Database(_))));
    assert_eq!(count(), 0);
    store.writer.lock().execute_batch("DROP TRIGGER fail").unwrap();
    let event = store.append(&id, None, &body, None, None, None).unwrap().event;
    assert_eq!(event.seq, Seq::new(1));
    assert_eq!(count(), 3);

    store.writer.lock().execute("DELETE FROM command_output WHERE chunk=1", []).unwrap();
    assert!(matches!(store.read_events(&id, event.seq, 1, u64::MAX, false), Err(StoreError::Database(_))));
    assert!(matches!(crate::store::find::page(&store, None, "missing"), Err(crate::store::ReaderError::Incomplete)));
    store.writer.lock().execute("DELETE FROM events WHERE session_id='s'", []).unwrap();
    assert_eq!(count(), 0);
}

#[test]
fn recent_work_applies_the_original_size_limit_before_counting_the_last_256_events() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = SessionId::from("s");
    let fits = 512 * 1024 - serde_json::to_vec(&result("")).unwrap().len();
    let mut batch = vec![
        (1, user_prompt("run")),
        (2, taken(Seq::new(1))),
        (3, command("m", "c", "pwd", None)),
        (4, result(&"a".repeat(fits))),
    ];
    batch.extend((5..259).map(|i| (i, text("m", "working"))));
    batch.push((259, result(&"b".repeat(fits + 1))));
    store.seed_events(&id, &batch).unwrap();

    let history = store.history_through(&id, None).unwrap();
    assert!(
        history
            .iter()
            .any(|item| matches!(item, HistoryItem::Tool { output, .. } if output.contains(&"a".repeat(3000))))
    );
}

proptest! {
    #![proptest_config(Config { cases: 12, rng_seed: RngSeed::Fixed(17), ..Config::default() })]
    #[test]
    fn replacing_seeded_output_preserves_the_event_and_removes_old_chunks(n in 1..=17000usize, suffix in ".{0,32}") {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let id = SessionId::from("s");
        let seq = Seq::new(1);
        store.seed_events(&id, &[(1, result(&"a".repeat(65537)))]).unwrap();
        for output in [format!("{}{suffix}", "🌱\n\"".repeat(n)), "a".repeat(4096)] {
            let body = result(&output);
            store.seed_update_event(&id, seq, 2, &body).unwrap();

            let count = store.reader.lock()
                .query_row("SELECT count(*) FROM command_output", [], OneValue::read::<usize>).unwrap();
            prop_assert_eq!(count, if output.len() > 4096 { output.len().div_ceil(65536) } else { 0 });
            prop_assert_eq!(&store.read_events(&id, seq, 1, u64::MAX, false).unwrap()[0].body, &body);
        }
    }
}

#[test]
fn migration_preserves_mixed_blocks_and_the_original_json_budget() {
    use crate::store::older::store_from_before;
    use crate::store::schema::BEFORE_REPOSITORIES;

    let dir = tempfile::tempdir().unwrap();
    let id = SessionId::from("s");
    let mut body = text("m", "progress");
    let EventBody::Assistant { blocks, .. } = &mut body else { unreachable!() };
    for (call, length) in [("a", 4096), ("b", 4097), ("c", 70000)] {
        blocks.push(fixtures::typed_result(call, command_output(&"x".repeat(length), Some(0), Ended::Exited), false));
    }
    let original = serde_json::to_string_pretty(&body).unwrap();
    let mode = serde_json::to_string(&crate::store::tests::idle_session(1).session.mode).unwrap();
    let rows = format!(
        "INSERT INTO sessions (id,workspace_id,agent,model,mode,effort,status,created_at_ms,updated_at_ms,last_seq)
            VALUES ('s','w','claude','sonnet','{mode}','high','idle',0,0,2);
         INSERT INTO events (session_id,seq,ts_ms,kind,place,body) VALUES
            ('s',1,1,'assistant',1,'{original}'), ('s',2,2,'assistant',2,'{original}');"
    );

    let store = store_from_before(dir.path(), BEFORE_REPOSITORIES, &rows);
    let read = |bytes| store.read_events(&id, Seq::new(1), 2, bytes, false).unwrap();
    let bytes = original.len() as u64;
    assert_eq!(read(bytes).len(), 1);
    let both = read(bytes + 1);
    assert_eq!(both.len(), 2);
    assert!(both.iter().all(|event| event.body == body));
    let conn = store.reader.lock();
    let count =
        conn.query_row("SELECT count(*) FROM command_output WHERE member IN (2,3)", [], OneValue::read::<usize>);
    assert_eq!(count.unwrap(), 6);
}

#[tokio::test]
async fn a_replayed_worker_result_keeps_one_copy_and_its_original_timing_after_reopening() {
    use protocol::event::{EventClock, EventTiming};
    use protocol::model::RunId;

    use crate::hub::tests::{carried_on, flushed, hub_in, hub_in_again, stand_in_worker, store_of};
    use crate::session::Item;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let run = RunId::new(7);
    let live = carried_on(&hub, &stand_in_worker(&hub), run);
    let body = result(&"🌱".repeat(17000));
    let send = |n, event, replayed| Item::Event {
        run,
        seq: Some(n),
        timing: Some(EventTiming { occurred_at_ms: 91, clock: EventClock::Worker, replayed }),
        body: Box::new(event),
        raw: Some("raw line".into()),
        attachments: Vec::new(),
    };
    live.send_item(send(1, command("m", "c", "pwd", None), false)).await;
    live.send_item(send(2, body.clone(), false)).await;
    live.send_item(send(2, body.clone(), true)).await;
    flushed(&live).await;
    drop(live);
    drop(hub);

    let hub = hub_in_again(dir.path());
    let store = store_of(&hub);
    let id = "s".into();
    assert_eq!(store.recorded_from_worker(&id).unwrap(), Some((run, 2)));
    let log = store.read_events(&id, Seq::FIRST, 100, u64::MAX, true).unwrap();
    let returned = log.iter().filter(|e| e.body == body).collect::<Vec<_>>();
    assert_eq!(returned.len(), 1);
    assert_eq!(returned[0].raw.as_deref(), Some("raw line"));
    assert!(!returned[0].timing.unwrap().replayed);
    let db = store.reader.lock();
    let count = |sql| db.query_row(sql, [], OneValue::read::<usize>).unwrap();
    assert_eq!(count("SELECT count(*) FROM command_output"), 2);
    assert_eq!(count("SELECT count(*) FROM transcript_sources WHERE role='result'"), 1);
}
