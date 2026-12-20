use std::time::Duration;

use protocol::capability::settings::Settings;
use protocol::client::{ErrorCode, HubNotice};
use protocol::event::{AgentRunState, EventBody, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::{AgentKind, AskingToCompact, RecordKey, Seq, Session, SessionId, SessionStatus};
use protocol::prompt::Prompt;

use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, TIMEOUT, a_chat, a_turn, hub_with_stand_in_workers, the_agent_says};
use crate::store::now_ms;

fn log(hub: &Hub, chat: &SessionId) -> Vec<protocol::event::SessionEvent> {
    hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap()
}

async fn given(asked: &Asked, chat: &SessionId, seq: Seq) {
    waiting::task::until(TIMEOUT, "the prompt to be given", || asked.prompts_given(chat).contains(&seq)).await;
}

async fn told(feed: &mut crate::hub::Notices, chat: &SessionId, wanted: impl Fn(&Session) -> bool) -> Session {
    let next = async {
        loop {
            if let Ok(HubNotice::Session(told)) = feed.recv().await.map(std::sync::Arc::unwrap_or_clone)
                && told.id == *chat
                && wanted(&told)
            {
                return told;
            }
        }
    };
    tokio::time::timeout(TIMEOUT, next).await.expect("the feed never told of it")
}

#[tokio::test]
async fn a_prompt_sent_again_is_the_one_recorded_and_the_agent_is_given_it_once() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let send = || hub.session_prompt(chat.id.clone(), Some("msg-1".into()), Prompt::new("once"), None);

    let (first, sent_before) = send().await.unwrap();
    let (again, sent_again) = send().await.unwrap();
    given(&asked, &chat.id, first).await;
    // Commands run in turn, so once the next prompt is given, a second of the first would have been.
    let (next, _) = hub.session_prompt(chat.id.clone(), None, Prompt::new("next"), None).await.unwrap();
    given(&asked, &chat.id, next).await;

    assert_eq!((first, sent_before), (Seq::new(1), false));
    assert_eq!((again, sent_again), (first, true));
    let prompts = log(&hub, &chat.id).iter().filter(|e| matches!(e.body, EventBody::UserPrompt { .. })).count();
    assert_eq!(prompts, 2, "the first once, and the next");
    assert_eq!(asked.prompts_given(&chat.id), [first, next], "the agent was given it once");
}

#[tokio::test]
async fn the_feed_tells_of_a_prompt_sent_while_the_agent_works_until_the_agent_takes_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let (working, _) = hub.session_prompt(chat.id.clone(), None, Prompt::new("work"), None).await.unwrap();
    given(&asked, &chat.id, working).await;
    the_agent_says(&hub, &asked, &chat.id, [EventBody::PromptTaken { prompt: working }]).await;
    let mut feed = hub.subscribe_feed();

    let (steered, _) = hub.session_prompt(chat.id.clone(), None, Prompt::new("steered"), None).await.unwrap();
    let waiting = told(&mut feed, &chat.id, |told| told.untaken.as_deref() == Some(&[steered][..])).await;
    given(&asked, &chat.id, steered).await;
    the_agent_says(&hub, &asked, &chat.id, [EventBody::PromptTaken { prompt: steered }]).await;
    let taken = told(&mut feed, &chat.id, |told| told.untaken.as_deref() == Some(&[][..])).await;

    assert_eq!(waiting.asking_to_compact(), AskingToCompact::AfterTheTurn);
    assert_eq!(taken.status, SessionStatus::Running, "before its turn has ended");
}

#[tokio::test]
async fn stopping_a_chat_with_nothing_running_is_harmless() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;

    hub.session_cancel(chat.id.clone()).await.unwrap();

    assert_eq!(hub.session_get(chat.id.clone()).await.unwrap().status, SessionStatus::Idle);
}

/// Setup ends as soon as it's told to stop, which is when the agent would be given a prompt still waiting for it.
#[tokio::test]
async fn stopping_takes_back_a_prompt_waiting_for_setup_before_it_stops_setup() {
    use crate::hub::setup::SetupGate;
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    waiting::task::until(TIMEOUT, "the first setup to finish", || hub.setup_gates.lock().is_empty()).await;
    let (gate, mut stopped) = SetupGate::stoppable();
    hub.setup_gates.lock().insert(workspace.id.clone(), gate);
    let (waiting, _) = hub.session_prompt(chat.id.clone(), None, Prompt::new("once it's set up"), None).await.unwrap();
    let setup = tokio::spawn({
        let (hub, workspace) = (hub.clone(), workspace.id.clone());
        async move {
            stopped.wait_for(|stop| *stop).await.unwrap();
            hub.setup_gates.lock().remove(&workspace);
        }
    });

    hub.session_cancel(chat.id.clone()).await.unwrap();
    setup.await.unwrap();
    hub.live_session(&chat.id).await.unwrap().delivered().await;

    let dropped =
        |e: &protocol::event::SessionEvent| matches!(e.body, EventBody::PromptDropped { prompt } if prompt == waiting);
    assert!(log(&hub, &chat.id).iter().any(dropped));
    assert!(asked.prompts_given(&chat.id).is_empty());
}

#[tokio::test]
async fn an_agent_counts_as_busy_from_the_moment_the_hub_records_the_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    waiting::task::until(TIMEOUT, "the hub to be idle", || hub.status().is_idle()).await;

    let (seq, _) = hub.session_prompt(chat.id.clone(), None, Prompt::new("still here"), None).await.unwrap();
    assert!(!hub.status().is_idle());
    given(&asked, &chat.id, seq).await;
    let ended = [EventBody::PromptTaken { prompt: seq }, turn_ended(TurnOutcome::Success), idle()];
    the_agent_says(&hub, &asked, &chat.id, ended).await;

    assert!(hub.status().is_idle(), "it's idle once the turn has ended");
}

fn idle() -> EventBody {
    EventBody::AgentState { state: AgentRunState::Idle }
}

#[tokio::test(start_paused = true)]
async fn a_restart_waits_for_prompt_handoff_even_when_the_status_is_idle() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let handoff = hub.prompt_guard().await.unwrap();
    assert!(hub.status().is_idle());

    hub.request_restart();
    assert!(tokio::time::timeout(Duration::from_secs(1), hub.shutdown.notified()).await.is_err());
    drop(handoff);

    tokio::time::timeout(TIMEOUT, hub.shutdown.notified()).await.unwrap();
    assert!(hub.restarting());
}

#[tokio::test]
async fn a_hub_restarts_once_the_worker_has_the_prompt_even_before_the_agent_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    waiting::task::until(TIMEOUT, "the first setup to finish", || hub.setup_gates.lock().is_empty()).await;
    hub.workers.lock().remove(&workspace.id);
    let gate = hub.worker_gate(&workspace.id);
    let held = gate.lock().await;
    let send = || hub.session_prompt(chat.id.clone(), Some("first".into()), Prompt::new("start here"), None);
    let request = crate::hub::Counted::request(&hub);
    hub.request_restart();
    tokio::task::yield_now().await;
    let (seq, _) = send().await.unwrap();
    drop(request);
    let early = tokio::time::timeout(Duration::from_millis(300), hub.shutdown.notified()).await;
    assert!(early.is_err(), "the hub went to restart while the prompt still needed a worker");
    drop(held);
    tokio::time::timeout(TIMEOUT, hub.shutdown.notified()).await.expect("the hub never went to restart");
    assert!(hub.restarting());
    let again = send().await;
    let late = hub.session_prompt(chat.id.clone(), None, Prompt::new("too late"), None).await;

    assert_eq!(again.unwrap(), (seq, true));
    assert_eq!(late.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(hub.store.prompt_lines(&chat.id).unwrap().len(), 1);
    assert_eq!(asked.prompts_given(&chat.id), [seq]);
    assert_eq!(hub.store.untaken_prompts().unwrap(), [(chat.id, vec![seq])]);
}

#[tokio::test]
async fn closing_a_chat_nothing_was_sent_in_deletes_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, used) = a_chat(&hub).await;
    a_turn(&hub, &asked, &used.id, Prompt::new("keep me"), None).await;
    let unchanged = Settings::default();
    let unused = hub.session_create(workspace.id.clone(), AgentKind::Claude, unchanged, None).await.unwrap();
    let mut feed = hub.subscribe_feed();

    let closed = hub.session_close(unused.id.clone()).await.unwrap();

    assert_eq!(closed.closed_at_ms, None, "the reply is the chat as it was");
    let removed = std::iter::from_fn(|| feed.try_recv().ok().map(std::sync::Arc::unwrap_or_clone)).find_map(|notice| {
        let HubNotice::Removed { record, rev } = notice else { return None };
        Some((record, rev))
    });
    let (record, rev) = removed.expect("the feed told of its removal");
    assert_eq!(record, RecordKey::Session { id: unused.id.clone() });
    assert!(rev > closed.rev);
    let listed: Vec<_> = hub.session_list(workspace.id.clone()).await.unwrap().into_iter().map(|s| s.id).collect();
    assert_eq!(listed, [used.id]);
    let again = hub.session_close(unused.id.clone()).await.map_err(|e| e.code);
    let prompted = hub.session_prompt(unused.id.clone(), None, Prompt::new("hello?"), None).await.map_err(|e| e.code);
    assert_eq!((again.err(), prompted.err()), (Some(ErrorCode::NotFound), Some(ErrorCode::NotFound)));
}

#[tokio::test]
async fn each_turn_ends_saying_when_it_started_and_the_record_says_when_the_newest_did() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;

    a_turn(&hub, &asked, &chat.id, Prompt::new("hello"), None).await;
    let first = now_ms();
    waiting::task::until(TIMEOUT, "the hub's clock to move on", || now_ms() > first).await;
    a_turn(&hub, &asked, &chat.id, Prompt::new("hello again"), None).await;

    let events = log(&hub, &chat.id);
    let prompted: Vec<_> =
        events.iter().filter(|e| matches!(e.body, EventBody::UserPrompt { .. })).map(|e| Some(e.ts_ms)).collect();
    let ended: Vec<_> = events
        .iter()
        .filter_map(|e| {
            let EventBody::TurnEnded { started_at_ms, .. } = e.body else { return None };
            Some(started_at_ms)
        })
        .collect();
    assert_ne!(prompted[0], prompted[1], "the turns have to start apart to tell them apart");
    assert_eq!(ended, prompted);
    assert_eq!(hub.session_get(chat.id.clone()).await.unwrap().turn_started_at_ms, prompted[1]);
}

#[tokio::test]
async fn a_durable_prompt_records_its_sequence_and_can_still_name_the_chat_and_workspace() {
    use crate::store::operations::{Operation, Saved};

    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    let operation = Operation::new([1; 32], [2; 32]);
    let send = hub.session_prompt(chat.id.clone(), Some("msg-1".into()), Prompt::new("Name both"), None);
    let (seq, duplicate) = operation.run(send).await.unwrap();
    assert!(!duplicate);
    assert_eq!(hub.recorded(operation).await.unwrap(), Some(Saved::Sent(seq)));
    assert!(hub.session_get(chat.id).await.unwrap().title.is_some());
    assert!(hub.workspace(&workspace.id).await.unwrap().title.is_some());
}
