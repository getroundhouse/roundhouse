use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use protocol::capability::calls::call::{MessageSubagent, Runs, WaitForSubagents};
use protocol::capability::calls::output::Ended;
use protocol::capability::calls::{Call, CallOutput};
use protocol::capability::turns::OwnTurn;
use protocol::event::{AgentTask, ContentBlock, EndedTask, EventBody, TaskChange, TaskKind, TaskOutcome};
use protocol::fixtures::events::{command, subagent, subagent_ended, subagent_started, text, typed_call, typed_result};
use protocol::fixtures::{self, command_output};
use protocol::model::{RunId, Seq};

use crate::store::tests::{idle_session, open_in, store_with_session};
use crate::store::{OneValue, Store, StoreError};

pub(super) fn append(store: &Store, body: &EventBody, run: u64) {
    store.append(&"s".into(), Some(RunId::new(run)), body, None, None, None).unwrap();
}

fn sources(store: &Store, through: u64) -> Vec<String> {
    let db = store.reader.lock();
    db.prepare(
        "SELECT printf('%d.%d %s %d.%d',seq,member,role,source_seq,source_member)
        FROM transcript_sources WHERE session_id='s' AND source_seq<=?1 AND seq<=?1
        ORDER BY source_seq,source_member,role",
    )
    .unwrap()
    .query_map([through], OneValue::read)
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

pub(super) fn verify_replay(store: &Store) {
    let snapshot = || {
        let db = store.reader.lock();
        db.prepare(
            "SELECT json_array(seq, member, call, launch, untranslated, target) FROM transcript_calls WHERE session_id='s'
             UNION ALL
             SELECT json_array(source_seq, source_member, role, seq, member, task, child)
             FROM transcript_sources WHERE session_id='s'
             UNION ALL
             SELECT json_array(child,newest,edited,seq,member,position,context_only,prompt_place,asked,settled,taken)
             FROM transcript_items JOIN transcript_documents USING(doc) WHERE session_id='s' ORDER BY 1",
        )
        .unwrap()
        .query_map([], OneValue::read::<String>)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
    };
    let before = snapshot();
    let mut db = store.writer.lock();
    let tx = db.transaction().unwrap();
    super::super::backfill::rebuild(&tx, &"s".into()).unwrap();
    tx.commit().unwrap();
    drop(db);
    assert_eq!(snapshot(), before);
}

fn result(id: &str) -> EventBody {
    typed_result(id, command_output("done", Some(0), Ended::Exited), false)
}

fn init(id: &str) -> EventBody {
    fixtures::conversation_opened(id.into())
}

#[test]
fn resumed_work_names_the_earlier_block_and_keeps_the_return_and_failure_separate() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    append(&store, &init("original"), 1);
    let mut calls = command("m", "c", "pwd", None);
    let EventBody::Assistant { blocks, .. } = &mut calls else { unreachable!() };
    blocks.push(ContentBlock::text("next"));
    blocks.push(ContentBlock::Call { id: "d".into(), call: Call::Command(fixtures::typed_command("ls")) });
    append(&store, &calls, 1);
    drop(store);
    let store = open_in(dir.path());
    append(&store, &init("original"), 2);
    let mut returns = text("answer", "ready");
    let EventBody::Assistant { blocks, .. } = &mut returns else { unreachable!() };
    for (id, ended) in [("d", Ended::Exited), ("c", Ended::Backgrounded { task: "t".into() })] {
        blocks.push(fixtures::typed_result(id, command_output(&"🌱".repeat(17000), None, ended), false));
    }
    append(&store, &returns, 2);
    let ending = EventBody::TaskChanged {
        task: "t".into(),
        change: TaskChange::Ended,
        call: None,
        outcome: Some(TaskOutcome::Failed),
    };
    drop(store);
    let store = open_in(dir.path());
    append(&store, &ending, 3);
    append(&store, &own("t"), 3);
    assert_eq!(sources(&store, 3), Vec::<String>::new());
    assert_eq!(sources(&store, 4), ["2.2 result 4.1", "2.0 result 4.2", "2.0 task 4.2"]);
    assert_eq!(sources(&store, 6), ["2.2 result 4.1", "2.0 result 4.2", "2.0 task 4.2", "2.0 outcome 5.0"]);
    verify_replay(&store);
    let history = store.read_events(&"s".into(), Seq::new(4), 2, u64::MAX, false).unwrap();
    assert_eq!(history[0].body, returns);
    assert_eq!(history[1].body, ending);
}

fn own(task: &str) -> EventBody {
    let ended = EndedTask { task: AgentTask::new(task, TaskKind::Command), outcome: TaskOutcome::Failed, wait: None };
    EventBody::OwnTurn(OwnTurn::TaskEnded { ended: vec![ended] })
}

#[test]
fn a_relisted_task_can_name_the_call_but_disappearing_and_conflicting_lists_give_no_outcome() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let listed = |calls: &[&str]| EventBody::AgentTasks {
        tasks: calls
            .iter()
            .map(|id| AgentTask { call: Some((*id).into()), ..AgentTask::new("job", TaskKind::Command) })
            .collect(),
        stopped: vec![],
    };
    let call = command("m", "first", "pwd", None);
    let generic = typed_result("first", CallOutput::Backgrounded { task: None }, false);
    store
        .seed_events(
            &"s".into(),
            &[(1, call), (2, generic), (3, listed(&["first"])), (4, listed(&[])), (5, own("job"))],
        )
        .unwrap();
    assert_eq!(sources(&store, 4), ["1.0 result 2.0", "1.0 task 3.0"]);
    assert_eq!(sources(&store, 5).last().unwrap(), "1.0 outcome 5.0");
    store.seed_update_event(&"s".into(), Seq::new(4), 4, &listed(&["other"])).unwrap();
    assert_eq!(sources(&store, 5), sources(&store, 4));
}

fn start(id: &str, child: &str) -> EventBody {
    let mut body = subagent_started(id, "review", "check", "read it");
    let EventBody::SubagentStarted { subagent, .. } = &mut body else { unreachable!() };
    *subagent = Some(child.into());
    body
}

#[test]
fn a_nested_child_keeps_its_launch_and_only_a_reported_send_explains_a_later_turn() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let nested = |mut body| {
        let EventBody::Assistant { subagent, .. } = &mut body else { unreachable!() };
        *subagent = Some("parent".into());
        body
    };
    let launch = |id| subagent("m", id, "review", "check", "read it", Runs::Background);
    let send = typed_call(
        "m",
        "b",
        Call::MessageSubagent(MessageSubagent { subagent: "child".into(), message: "again".into() }),
    );
    let wait = typed_call(
        "m",
        "w",
        Call::WaitForSubagents(WaitForSubagents { subagents: vec!["parent".into(), "child".into()], timeout_ms: None }),
    );
    let end = subagent_ended("child", "done", 0);
    for event in [
        launch("root"),
        start("root", "parent"),
        nested(launch("a")),
        start("a", "child"),
        end.clone(),
        nested(send),
        start("b", "child"),
        end.clone(),
        nested(wait),
        start("a", "child"),
        end,
        start("w", "other"),
        start("a", "different"),
    ] {
        append(&store, &event, 1);
    }
    assert_eq!(
        sources(&store, 20),
        [
            "1.0 launch 2.0",
            "3.0 launch 4.0",
            "4.0 report 5.0",
            "6.0 cause 7.0",
            "3.0 restart 7.0",
            "7.0 report 8.0",
            "3.0 restart 10.0",
            "10.0 report 11.0"
        ]
    );
    assert_eq!(store.get_subagent(&"s".into(), &"child".into()).unwrap().unwrap().call.as_str(), "a");
    verify_replay(&store);
}

#[test]
fn a_result_needs_one_earlier_call_in_the_same_chat_document_and_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut other = idle_session(1);
    other.session.id = "other".into();
    store.insert_session(&other, None).unwrap();
    let call = |id| command("m", id, "pwd", None);
    store.append(&"other".into(), None, &call("foreign"), None, None, None).unwrap();
    let mut child = result("c");
    let EventBody::AgentUser { subagent, .. } = &mut child else { unreachable!() };
    *subagent = Some("nested".into());
    for event in [
        init("one"),
        result("foreign"),
        result("missing"),
        call("c"),
        child,
        result("c"),
        result("c"),
        call("d"),
        call("d"),
        result("d"),
        call("e"),
        init("two"),
        result("e"),
        call(""),
        result(""),
    ] {
        append(&store, &event, 1);
    }
    assert_eq!(sources(&store, 15), ["4.0 result 6.0"]);
    verify_replay(&store);
}

#[test]
fn a_failed_link_rolls_back_the_event_and_chunks_and_deleting_the_log_removes_every_reference() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    append(&store, &command("m", "a", "pwd", None), 1);
    let result = typed_result("a", command_output(&"a".repeat(70000), Some(0), Ended::Exited), false);
    let count = |table| {
        store.reader.lock().query_row(&format!("SELECT count(*) FROM {table}"), [], OneValue::read::<usize>).unwrap()
    };
    store
        .writer
        .lock()
        .execute_batch("CREATE TRIGGER fail BEFORE INSERT ON transcript_sources BEGIN SELECT raise(ABORT,'fail'); END;")
        .unwrap();
    assert!(matches!(store.append(&"s".into(), None, &result, None, None, None), Err(StoreError::Database(_))));
    assert_eq!((count("events"), count("command_output")), (1, 0));
    store.writer.lock().execute_batch("DROP TRIGGER fail").unwrap();
    append(&store, &result, 1);
    assert_eq!(sources(&store, 2), ["1.0 result 2.0"]);
    store.writer.lock().execute("DELETE FROM events WHERE session_id='s'", []).unwrap();
    assert_eq!((count("transcript_calls"), count("transcript_sources")), (0, 0));
}

proptest! {
    #![proptest_config(Config { cases: 16, rng_seed: RngSeed::Fixed(81), ..Config::default() })]
    #[test]
    fn later_events_do_not_change_the_links_at_a_cutoff(events in prop::collection::vec((any::<bool>(), 0..4u8), 1..25)) {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let mut prefixes = Vec::new();
        for (call, id) in events {
            let id = id.to_string();
            let event = if call { command("m", &id, "pwd", None) } else { result(&id) };
            append(&store, &event, 1);
            prefixes.push(sources(&store, 100));
        }
        verify_replay(&store);
        for (n, prefix) in (1..).zip(prefixes) {
            prop_assert_eq!(sources(&store, n), prefix);
        }
    }
}

#[test]
fn another_conversation_cannot_claim_the_result_or_hide_the_original_launch() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    append(&store, &init("original"), 1);
    append(&store, &command("m", "c", "pwd", None), 1);
    append(&store, &subagent("m", "launch", "review", "check", "read", Runs::Background), 1);
    for (run, conversation) in [(2, "other"), (3, "original")] {
        append(&store, &init(conversation), run);
        append(&store, &result("c"), run);
        append(&store, &start("launch", "child"), run);
    }
    assert_eq!(sources(&store, 9), ["2.0 result 8.0", "3.0 launch 9.0"]);
    verify_replay(&store);
}

#[test]
fn a_task_ending_can_name_a_call_directly_without_a_tool_return_or_a_list() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    append(&store, &command("m", "a", "pwd", None), 1);
    let ending = EventBody::TaskChanged {
        task: "t".into(),
        change: TaskChange::Ended,
        call: Some("a".into()),
        outcome: Some(TaskOutcome::Failed),
    };
    append(&store, &ending, 2);
    append(&store, &own("t"), 2);
    assert_eq!(sources(&store, 3), ["1.0 outcome 2.0"]);
    verify_replay(&store);
}

#[test]
fn recovery_and_a_fresh_launch_prevent_links_even_when_the_native_id_repeats() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut recovered = init("a");
    let EventBody::AgentInit { recovered: flag, .. } = &mut recovered else { unreachable!() };
    *flag = true;
    let mut fresh = fixtures::started_claiming(protocol::capability::Capabilities::default());
    let EventBody::AgentStarted { resumed, .. } = &mut fresh else { unreachable!() };
    *resumed = false;
    append(&store, &init("a"), 1);
    append(&store, &command("m", "a", "pwd", None), 1);
    append(&store, &recovered, 2);
    append(&store, &init("a"), 2);
    append(&store, &result("a"), 2);
    append(&store, &command("m", "b", "pwd", None), 2);
    append(&store, &fresh, 3);
    append(&store, &init("a"), 3);
    append(&store, &result("b"), 3);
    assert!(sources(&store, 9).is_empty());
    verify_replay(&store);
}

#[test]
fn an_approval_links_both_ways_and_only_its_own_denied_call_explains_the_resolution() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let request = |id, call| fixtures::typed_request(id, call, Call::Command(fixtures::typed_command("ls")));
    let denied = |id| EventBody::AgentUser {
        subagent: None,
        blocks: vec![ContentBlock::text("answer"), fixtures::typed_denied(id, "no", None)],
    };
    let drop_call = |id: &str| EventBody::ToolCallDropped { tool_use_id: id.into() };
    for event in [
        command("m", "a", "ls", None),
        request("a1", "a"),
        text("m", "waiting"),
        fixtures::decided("a1", fixtures::deny(None)),
        denied("a"),
        fixtures::cancelled("a1"),
        command("m", "b", "ls", None),
        request("b1", "b"),
        fixtures::cancelled("b1"),
        denied("b"),
        request("c1", "c"),
        request("c1", "c"),
        fixtures::decided("c1", fixtures::deny(None)),
        command("m", "c", "ls", None),
        command("m", "c", "ls", None),
        drop_call("c"),
        command("m", "d", "ls", None),
        drop_call("d"),
        drop_call("d"),
    ] {
        append(&store, &event, 1);
    }
    assert_eq!(sources(&store, 3), Vec::<String>::new());
    assert_eq!(
        sources(&store, 19),
        [
            "4.0 request 2.0",
            "2.0 resolution 4.0",
            "4.0 denial 5.1",
            "1.0 result 5.1",
            "9.0 request 8.0",
            "8.0 resolution 9.0",
            "7.0 result 10.1",
            "17.0 dropped 18.0"
        ]
    );
    verify_replay(&store);
}
