use super::super::ingest::{heard_before, the_hub_allows};
use super::super::reports::speaks_for_the_session;
use super::super::*;

fn context(used_tokens: u64) -> ContextUsage {
    ContextUsage { used_tokens, max_tokens: 200_000, model_tokens: None, max_set_by: None, parts: Vec::new() }
}

#[test]
fn only_the_run_going_speaks_for_the_session() {
    let (going, replaced) = (RunId::new(2), RunId::new(1));

    assert!(speaks_for_the_session(Some(going), going));
    assert!(!speaks_for_the_session(Some(going), replaced), "a replaced run's");
    assert!(!speaks_for_the_session(None, going), "a run that has exited");
}

/// A worker sends a hub that connects to it what it sent the last hub, which may have recorded some of it.
#[test]
fn what_a_worker_sends_again_is_taken_in_once() {
    let (first, next) = (RunId::new(3), RunId::new(4));
    let mut recorded = Some((first, 5));
    let heard: Vec<_> = [4, 5, 6, 7].into_iter().map(|seq| heard_before(&mut recorded, first, seq)).collect();
    assert_eq!(heard, [true, true, false, false], "only what came after the last recorded");
    assert_eq!(recorded, Some((first, 7)));
    assert!(heard_before(&mut recorded, first, 7), "and each only once");
    assert!(!heard_before(&mut recorded, next, 2), "another run's event is never the same, whatever its number");
    assert_eq!(recorded, Some((next, 2)));
    let mut never = None;
    assert!(!heard_before(&mut never, first, 1), "nothing is before the first");
}

#[test]
fn the_hub_allows_only_a_tools_use_asked_about_with_full_access_and_only_when_set_to() {
    use protocol::capability::approvals::{ApprovalMode, Asks, Request};
    use protocol::fixtures::{asking, full_access, plan, plan_mode, to_run};

    let asked = |asks: Asks, always: bool| Request { asks, suggested: Vec::new(), always, why: None };
    for agent in [protocol::model::AgentKind::Codex, protocol::model::AgentKind::Antigravity] {
        assert!(!the_hub_allows(agent, full_access(), &asked(to_run("ls"), true), true));
    }
    for always in [true, false] {
        assert!(
            the_hub_allows(protocol::model::AgentKind::Claude, full_access(), &asked(to_run("ls"), always), true),
            "a call, asked always or not"
        );
    }
    assert!(
        !the_hub_allows(protocol::model::AgentKind::Claude, full_access(), &asked(to_run("ls"), true), false),
        "only when set to"
    );
    for mode in [plan_mode(), ApprovalMode::UNKNOWN] {
        assert!(
            !the_hub_allows(protocol::model::AgentKind::Claude, mode, &asked(to_run("ls"), true), true),
            "{mode:?} asks the person"
        );
    }
    for asks in [asking(Vec::new()), plan("Do it"), Asks::Unknown] {
        assert!(
            !the_hub_allows(protocol::model::AgentKind::Claude, full_access(), &asked(asks.clone(), true), true),
            "{asks:?} is the person's to answer"
        );
    }
}

fn known<T>(observed: protocol::model::Observed<T>) -> Option<T> {
    match observed {
        protocol::model::Observed::Current { value } | protocol::model::Observed::AsOf { value, .. } => Some(value),
        protocol::model::Observed::NotKnown | protocol::model::Observed::Unknown => None,
    }
}

#[tokio::test]
async fn a_report_its_run_doesnt_claim_is_dropped() {
    use protocol::capability::{Capabilities, Claimed, Report};
    use protocol::model::{Observation, RunCapabilities};

    use crate::hub::tests::{carried_on, flushed, hub_in, stand_in_worker};

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let link = stand_in_worker(&hub);
    let run = RunId::new(2);
    let live = carried_on(&hub, &link, run);
    let held = |claims: Capabilities| live.state.lock().capabilities = Some(RunCapabilities::new(run, claims));
    let reported = async |used_tokens| {
        let report = Report::Context { context: context(used_tokens) };
        live.send_item(Item::Report { run, report, seq: None, timing: None }).await;
        flushed(&live).await;
        let listed = hub.session_records(live.id.clone()).await.unwrap().observations;
        listed.into_iter().find_map(|observation| {
            let Observation::SessionContext { context, .. } = observation else { return None };
            known(context).map(|context| context.used_tokens)
        })
    };

    held(Capabilities::default());
    assert_eq!(reported(1).await, None, "a run that doesn't claim it");
    let mut usage = Capabilities::default();
    usage.context.usage = Some(Claimed {});
    held(usage);
    assert_eq!(reported(3).await, Some(3), "a run that claims it");
}

fn todo_item(text: &str, status: protocol::capability::output::TodoStatus) -> protocol::capability::output::Todo {
    protocol::capability::output::Todo {
        id: None,
        text: text.into(),
        status,
        doing: None,
        priority: None,
        after: Vec::new(),
    }
}

fn todos_session(
    dir: &std::path::Path,
) -> (std::sync::Arc<crate::hub::Hub>, std::sync::Arc<crate::session::LiveSession>, RunId) {
    use protocol::capability::{Capabilities, Claimed};
    use protocol::model::RunCapabilities;

    use crate::hub::tests::{carried_on, hub_in, stand_in_worker};

    let hub = hub_in(dir);
    let link = stand_in_worker(&hub);
    let run = RunId::new(2);
    let live = carried_on(&hub, &link, run);
    let mut claims = Capabilities::default();
    claims.output.todos = Some(Claimed {});
    live.state.lock().capabilities = Some(RunCapabilities::new(run, claims));
    (hub, live, run)
}

async fn kept_todos(
    hub: &crate::hub::Hub,
    live: &crate::session::LiveSession,
) -> Option<protocol::capability::output::TodoList> {
    hub.session_records(live.id.clone()).await.unwrap().observations.into_iter().find_map(|observation| {
        let protocol::model::Observation::SessionTodos { todos, .. } = observation else { return None };
        known(todos)
    })
}

#[tokio::test]
async fn the_agents_to_do_list_is_kept_as_an_observation_and_moves_nothing_of_the_sessions_record() {
    use protocol::capability::Report;
    use protocol::capability::output::{TodoList, TodoStatus};

    use crate::hub::tests::flushed;

    let dir = tempfile::tempdir().unwrap();
    let (hub, live, run) = todos_session(dir.path());
    let todos = |status| TodoList { items: vec![todo_item("Write it", status)], note: Some("One step".into()) };
    let recorded = async |said: TodoList| {
        live.send_item(Item::Report { run, report: Report::Todos(said), seq: None, timing: None }).await;
        flushed(&live).await;
        let id = live.id.clone();
        let session = hub.blocking(move |store| store.get_session(&id)).await.unwrap().session;
        (kept_todos(&hub, &live).await, session.rev)
    };

    let (kept, first) = recorded(todos(TodoStatus::InProgress)).await;
    assert_eq!(kept, Some(todos(TodoStatus::InProgress)));
    assert_eq!(recorded(todos(TodoStatus::InProgress)).await.1, first, "the same list again");
    let (kept, done) = recorded(todos(TodoStatus::Done)).await;
    assert_eq!(kept, Some(todos(TodoStatus::Done)));
    assert_eq!(done, first, "nor a change");
}

#[tokio::test]
async fn finished_todos_clear_on_the_next_prompt_while_unfinished_ones_stay() {
    use protocol::capability::Report;
    use protocol::capability::output::{TodoList, TodoStatus};
    use protocol::prompt::{Prompt, PromptFrom};

    use crate::hub::tests::flushed;

    let dir = tempfile::tempdir().unwrap();
    let (hub, live, run) = todos_session(dir.path());
    let send_prompt = async |text: &str| {
        let body = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new(text), from: PromptFrom::Person };
        live.record(crate::session::Origin::Hub, body, None).await.unwrap();
    };

    let active = TodoList {
        items: vec![todo_item("First", TodoStatus::Done), todo_item("Second", TodoStatus::InProgress)],
        note: None,
    };
    live.send_item(Item::Report { run, report: Report::Todos(active.clone()), seq: None, timing: None }).await;
    flushed(&live).await;
    send_prompt("Keep going").await;
    assert_eq!(kept_todos(&hub, &live).await, Some(active), "unfinished steps stay when steering");

    let finished = TodoList {
        items: vec![todo_item("First", TodoStatus::Done), todo_item("Second", TodoStatus::Cancelled)],
        note: None,
    };
    live.send_item(Item::Report { run, report: Report::Todos(finished.clone()), seq: None, timing: None }).await;
    flushed(&live).await;
    assert_eq!(kept_todos(&hub, &live).await, Some(finished), "finished steps stay until the next prompt");

    send_prompt("Start the next thing").await;
    assert_eq!(kept_todos(&hub, &live).await, None, "finished steps clear on the next prompt");
}

/// No hub that stops between two writes can leave the log and the record saying different modes. What a replaced run
/// says, and a mode the record has already, change nothing.
#[tokio::test]
async fn the_mode_the_agent_says_is_written_only_with_the_event_that_says_it() {
    use protocol::fixtures::plan_mode;

    use crate::hub::tests::{carried_on, flushed, hub_in, stand_in_worker, store_of};
    use crate::store::columns::OneValue;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let link = stand_in_worker(&hub);
    let run = RunId::new(2);
    let live = carried_on(&hub, &link, run);
    let store = store_of(&hub);
    // How far the log had gone as of each write of the session's mode, which only recording an event moves.
    let watch = "CREATE TEMP TABLE mode_writes (seq INTEGER);
        CREATE TEMP TRIGGER mode_written AFTER UPDATE OF mode ON chat_execution BEGIN
            INSERT INTO mode_writes SELECT last_seq FROM chats WHERE id = NEW.chat_id;
        END";
    store.holding_writes().execute_batch(watch).unwrap();
    let says = async |run, mode| {
        let body = EventBody::AgentMode { mode, from: None };
        live.send_item(Item::Event {
            run,
            body: Box::new(body),
            raw: None,
            attachments: Vec::new(),
            seq: None,
            timing: None,
        })
        .await;
        flushed(&live).await;
    };
    let before = store.get_session(&live.id).unwrap().session.mode;
    let mut feed = hub.subscribe_feed();

    says(RunId::new(1), plan_mode()).await;
    says(run, plan_mode()).await;
    says(run, plan_mode()).await;

    assert_ne!(before, plan_mode());
    let log = store.read_events(&live.id, Seq::FIRST, 100, u64::MAX, false).unwrap();
    let said: Vec<i64> = log
        .iter()
        .filter(|event| matches!(event.body, EventBody::AgentMode { .. }) && event.run == Some(run))
        .map(|event| event.seq.get().cast_signed())
        .collect();
    let written: Vec<i64> = {
        let writes = store.holding_writes();
        let mut statement = writes.prepare("SELECT seq FROM mode_writes ORDER BY rowid").unwrap();
        statement.query_map([], OneValue::read).unwrap().collect::<Result<_, _>>().unwrap()
    };
    assert_eq!(said.len(), 2, "each is in the log");
    assert_eq!(written, [said[0]], "once, as the first from the current run was recorded");
    assert_eq!(store.get_session(&live.id).unwrap().session.mode, plan_mode());
    assert_eq!(live.state.lock().execution.settings.mode, plan_mode(), "the next launch starts in it");
    let told = std::iter::from_fn(|| feed.try_recv().ok()).filter_map(|notice| {
        let protocol::client::HubNotice::Session(told) = &*notice else { return None };
        Some(told.mode)
    });
    assert_eq!(told.collect::<Vec<_>>(), [plan_mode()], "every client heard of it once");
}

#[test]
fn only_the_hub_can_issue_or_resolve_a_project_approval() {
    use protocol::event::EventBody;
    use protocol::fixtures::{approval_request, cancelled, plan};
    use protocol::model::ApprovalId;

    use super::super::ingest::from_worker;

    let reserved = ApprovalId::for_project_change("one");
    let ask = |id| approval_request(id, plan("Review this")).into();
    assert!(matches!(from_worker(ask(reserved.as_str())), EventBody::Notice { .. }));
    assert!(matches!(from_worker(cancelled(reserved.as_str())), EventBody::Notice { .. }));
    assert!(matches!(from_worker(ask("ordinary")), EventBody::ApprovalRequested { .. }));
    assert!(matches!(from_worker(cancelled("ordinary")), EventBody::ApprovalResolved { .. }));
}

#[test]
fn a_worker_cannot_record_chat_questions_or_commands_or_start_a_new_conversation() {
    use protocol::event::EventBody;
    use protocol::model::QuestionReply;
    use protocol::prompt::{Prompt, PromptFrom};

    use super::super::ingest::from_worker;
    let questions = serde_json::from_str(r#"[{"text":"Where?"}]"#).unwrap();
    let ask = EventBody::QuestionAsked { question_id: "q".into(), questions, reply: None, withdrawn: None };
    let reply =
        Box::new(QuestionReply { by: None, answers: vec![protocol::capability::asking::QuestionAnswer::default()] });
    let from = PromptFrom::QuestionReply {
        question_id: "q".into(),
        asked: protocol::model::Seq::FIRST,
        asked_at: protocol::model::Place::new(1),
        reply,
    };
    let answer = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("Skipped"), from };
    let switch = EventBody::AgentChanged {
        from: protocol::model::AgentKind::Claude,
        to: protocol::model::AgentKind::Codex,
        from_name: "First".into(),
        to_name: "Second".into(),
        history: protocol::capability::conversation::HistoryFormat::Messages,
    };
    let withdraw = EventBody::QuestionWithdrawn {
        question_id: "q".into(),
        asked: protocol::model::Seq::FIRST,
        why: "Done".into(),
    };
    let retry =
        EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("Continue"), from: PromptFrom::FreshContext };
    let command = protocol::fixtures::on_computer("c", "Mac", "make");
    let commands = [command.asked(), command.needs_approval("a"), command.started(), command.exited(0, "", "")];
    for event in [ask, answer, withdraw, switch, retry].into_iter().chain(commands) {
        assert!(matches!(from_worker(event), EventBody::Notice { .. }));
    }
}

#[tokio::test]
async fn diagnostics_are_logged_only_once_on_numbered_replay_and_cannot_impersonate_the_hub() {
    use protocol::event::diagnostic::{Report, Route};

    use crate::hub::tests::{carried_on, flushed, hub_in, stand_in_worker, store_of};
    let logs = telemetry_sdk::testing::Logs::capture();
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let run = RunId::new(7);
    let live = carried_on(&hub, &stand_in_worker(&hub), run);
    let before = store_of(&hub).get_session(&"s".into()).unwrap().session;
    let timing = protocol::event::EventTiming {
        occurred_at_ms: 900,
        clock: protocol::event::EventClock::Worker,
        replayed: true,
    };
    let send = |n, fact| Item::Event {
        run,
        seq: Some(n),
        timing: Some(timing),
        body: Box::new(EventBody::Diagnostic { fact: Box::new(fact) }),
        raw: Some("untrusted text".into()),
        attachments: Vec::new(),
    };
    for _ in 0..2 {
        live.send_item(send(3, Report::CredentialRequested { attempt: 1, route: Route::LaunchCache, can_reuse: None }))
            .await;
    }
    live.send_item(send(4, Report::RestartRequested { initiator: protocol::event::diagnostic::Initiator::Person }))
        .await;
    flushed(&live).await;
    let store = store_of(&hub);
    let events = store.read_events(&"s".into(), protocol::model::Seq::FIRST, 100, u64::MAX, true).unwrap();
    let entries = events.iter().filter_map(::diagnostics::Entry::recorded).collect::<Vec<_>>();
    let calls = entries.iter().filter(|e| e.fact.kind() == "credential_requested").collect::<Vec<_>>();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].timing, Some(timing));
    assert!(!entries.iter().any(|e| e.fact.kind() == "restart_requested"));
    assert_eq!(store.recorded_from_worker(&"s".into()).unwrap(), Some((run, 4)));
    let after = store.get_session(&"s".into()).unwrap().session;
    assert_eq!((after.status, after.reply_seq), (before.status, before.reply_seq));
    let reported = logs
        .events()
        .into_iter()
        .filter(|v| v["event"] == "session.diagnostic" && v["fields"]["kind"] == "credential_requested")
        .collect::<Vec<_>>();
    assert_eq!(reported.len(), 1);
    assert_eq!(reported[0]["fields"]["seq"], calls[0].seq.get());
    assert_eq!(reported[0]["fields"]["occurred_at_ms"], 900);
    assert_eq!(reported[0]["fields"]["clock"], "worker");
    assert_eq!(reported[0]["fields"]["replayed"], true);
    assert!(!logs.text().contains("untrusted text"));
}
