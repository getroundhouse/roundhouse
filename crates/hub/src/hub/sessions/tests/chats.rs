use std::time::Duration;

use protocol::event::{AgentRunState, AgentTask, EventBody, TaskKind, TurnOutcome};
use protocol::model::{AnswerSoFar, DecisionDraft, RunId, SessionId, SessionStatus, SoFar};
use protocol::prompt::{Prompt, PromptFrom};
use tokio::sync::broadcast::error::RecvError;

use super::super::*;
use crate::hub::tests::{carried_on, flushed, hub_in, stand_in_worker, writing};
use crate::session::{Item, LiveItem, LiveSession, Origin};
use crate::store::cancelled_approval;

const FROM_AGENT: Origin = Origin::Run { run: RunId::new(1), current: true, numbered: None };

const TIMEOUT: Duration = Duration::from_secs(10);

#[tokio::test]
async fn closing_an_unused_chat_lets_go_of_it_and_of_everyone_following_it() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = hub.live_session(&"s".into()).await.unwrap();
    let held = Arc::downgrade(&live);
    // Holding the chat while it waits, as the server does for each client following it.
    let mut following = live.subscribe();
    let follower = tokio::spawn(async move {
        let _holding = live;
        following.recv().await
    });

    hub.session_close("s".into()).await.unwrap();

    let heard = tokio::time::timeout(TIMEOUT, follower).await.expect("the follower was never let go").unwrap();
    assert!(matches!(heard, Err(RecvError::Closed)), "{heard:?}");
    waiting::task::until(TIMEOUT, "something still holds the chat", || held.upgrade().is_none()).await;
    assert!(hub.sessions.lock().live.is_empty());
}

#[test]
fn a_session_read_before_it_was_deleted_isnt_kept_once_it_has_been() {
    let mut sessions = Sessions::default();

    assert!(sessions.forget(&"s".into()).is_none(), "nothing of it was in memory");

    let kept = sessions.keep(&"s".into(), || panic!("a deleted session was started"));
    assert!(matches!(kept, Err(e) if e.code == ErrorCode::NotFound));
    assert!(sessions.live.is_empty());
}

#[tokio::test]
async fn a_question_answered_takes_what_was_typed_in_answer_and_the_feed_tells_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let answers = vec![AnswerSoFar { typed: "half".into(), ..AnswerSoFar::default() }];
    let typed = DecisionDraft { approval_id: "q".into(), so_far: SoFar::Answers { answers } };
    hub.session_decision_draft("s".into(), Some(typed)).await.unwrap();
    let mut feed = hub.subscribe_feed();
    let live = hub.live_session(&"s".into()).await.unwrap();

    live.record(Origin::Hub, cancelled_approval("q".into()), None).await.unwrap();

    let told = tokio::time::timeout(TIMEOUT, async {
        loop {
            if let Ok(HubNotice::Session(session)) = feed.recv().await.map(std::sync::Arc::unwrap_or_clone) {
                return session;
            }
        }
    });
    let session = told.await.expect("the feed never told of the chat");
    assert_eq!(session.decision_draft, None);
}

fn listed(count: usize) -> EventBody {
    let task = |i: usize| AgentTask::new(format!("t{i}"), TaskKind::Command);
    EventBody::AgentTasks { tasks: Vec::from_fn(count, task), stopped: Vec::new() }
}

async fn background_over(live: &LiveSession) {
    live.record(FROM_AGENT, listed(1), None).await.unwrap();
    live.record(FROM_AGENT, listed(0), None).await.unwrap();
}

fn picked_up() -> EventBody {
    EventBody::AgentInit { agent_session_id: None, model: None, cwd: None, mode: None, agent_version: None }
}

fn turn_ended() -> EventBody {
    EventBody::TurnEnded {
        outcome: TurnOutcome::Success,
        result: None,
        errors: vec![],
        duration_ms: None,
        cost_usd: None,
        num_turns: None,
        started_at_ms: None,
        models: Vec::new(),
        tokens: None,
        reroutes: Vec::new(),
        only_compacted: false,
        request_failed: false,
    }
}

fn states_from_the_hub(hub: &Hub) -> usize {
    let events = hub.store.read_events(&"s".into(), Seq::default(), 1000, u64::MAX, false).unwrap();
    events.iter().filter(|event| event.run.is_none() && matches!(event.body, EventBody::AgentState { .. })).count()
}

/// Being taken to be idle ends no turn, and if the agent picks up after all, that's a new turn, with a reply.
#[tokio::test(start_paused = true)]
#[expect(
    clippy::disallowed_methods,
    reason = "tokio's clock is paused, so sleeping moves it to either side of the time an agent has to pick up"
)]
async fn an_agent_that_doesnt_pick_up_again_after_its_work_in_the_background_is_taken_to_be_idle() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = hub.live_session(&"s".into()).await.unwrap();
    let reply = || hub.store.get_session(&"s".into()).unwrap().session.reply_seq;

    background_over(&live).await;
    assert_eq!(live.status(), SessionStatus::Background, "it's still at work until it picks up again");
    tokio::time::sleep(hub.timers.picks_up_within.checked_sub(Duration::from_secs(1)).unwrap()).await;
    flushed(&live).await;
    assert_eq!(live.status(), SessionStatus::Background, "it was taken to be idle too soon");
    tokio::time::sleep(Duration::from_secs(2)).await;
    flushed(&live).await;

    assert_eq!(live.status(), SessionStatus::Idle);
    assert_eq!(states_from_the_hub(&hub), 1);
    assert_eq!(reply(), Seq::default(), "being taken to be idle ended a turn");
    live.record(FROM_AGENT, picked_up(), None).await.unwrap();
    assert_eq!(live.status(), SessionStatus::Running, "the agent picking up late isn't a turn");
    let (ended, _) = live.record(FROM_AGENT, turn_ended(), None).await.unwrap();
    assert_eq!((live.status(), reply()), (SessionStatus::Idle, ended.seq), "its end is a reply");
}

#[tokio::test(start_paused = true)]
#[expect(
    clippy::disallowed_methods,
    reason = "tokio's clock is paused, so sleeping moves it to either side of the time an agent has to pick up"
)]
async fn an_agent_that_picks_up_again_isnt_taken_to_be_idle_later() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = hub.live_session(&"s".into()).await.unwrap();

    background_over(&live).await;
    live.record(FROM_AGENT, picked_up(), None).await.unwrap();
    tokio::time::sleep(hub.timers.picks_up_within + Duration::from_secs(1)).await;
    flushed(&live).await;

    assert_eq!(live.status(), SessionStatus::Running);
    assert_eq!(states_from_the_hub(&hub), 0);
}

/// The agent picks up again, and its next turn leaves it waiting again just before the first wait's timer is due,
/// which leaves the second wait to its own timer.
#[tokio::test(start_paused = true)]
#[expect(
    clippy::disallowed_methods,
    reason = "tokio's clock is paused, so sleeping moves it to either side of the time an agent has to pick up"
)]
async fn the_timer_of_an_earlier_wait_leaves_a_later_one_alone() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = hub.live_session(&"s".into()).await.unwrap();
    background_over(&live).await;
    live.record(FROM_AGENT, picked_up(), None).await.unwrap();
    tokio::time::sleep(hub.timers.picks_up_within.checked_sub(Duration::from_secs(1)).unwrap()).await;
    live.record(FROM_AGENT, listed(1), None).await.unwrap();
    live.record(FROM_AGENT, EventBody::AgentState { state: AgentRunState::Idle }, None).await.unwrap();
    live.record(FROM_AGENT, listed(0), None).await.unwrap();

    tokio::time::sleep(Duration::from_secs(2)).await;
    flushed(&live).await;
    assert_eq!(live.status(), SessionStatus::Background, "the first wait's timer ended the second");
    tokio::time::sleep(hub.timers.picks_up_within).await;
    flushed(&live).await;

    assert_eq!(live.status(), SessionStatus::Idle, "the second wait's own timer didn't end it");
    assert_eq!(states_from_the_hub(&hub), 1);
}

#[tokio::test(start_paused = true)]
#[expect(
    clippy::disallowed_methods,
    reason = "tokio's clock is paused, so sleeping moves it to either side of the time an agent has to pick up"
)]
async fn an_agent_carried_on_with_while_it_was_to_pick_up_again_is_taken_to_be_idle_if_it_doesnt() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let id: SessionId = "s".into();
    let last = hub.live_session(&id).await.unwrap();
    background_over(&last).await;
    // As the last hub goes, with its timer.
    last.end().await;
    hub.sessions.lock().live.remove(&id);
    let link = stand_in_worker(&hub);

    let live = carried_on(&hub, &link, RunId::new(1));

    assert_eq!(live.status(), SessionStatus::Background);
    tokio::time::sleep(hub.timers.picks_up_within + Duration::from_secs(1)).await;
    flushed(&live).await;
    assert_eq!(live.status(), SessionStatus::Idle);
    assert_eq!(states_from_the_hub(&hub), 1);
}

#[tokio::test(start_paused = true)]
#[expect(
    clippy::disallowed_methods,
    reason = "tokio's clock is paused, so sleeping moves it to either side of the time an agent has to pick up"
)]
async fn an_agent_that_drops_the_prompt_it_was_to_take_is_taken_to_be_idle_after_all() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = hub.live_session(&"s".into()).await.unwrap();
    live.record(FROM_AGENT, picked_up(), None).await.unwrap();
    live.record(FROM_AGENT, listed(1), None).await.unwrap();
    let next = EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("next"), from: PromptFrom::Person };
    let (prompt, _) = live.record(Origin::Hub, next, None).await.unwrap();
    live.record(FROM_AGENT, turn_ended(), None).await.unwrap();
    live.record(FROM_AGENT, listed(0), None).await.unwrap();
    tokio::time::sleep(hub.timers.picks_up_within + Duration::from_secs(1)).await;
    flushed(&live).await;
    assert_eq!(live.status(), SessionStatus::Background, "taken to be idle with a prompt still to take");

    live.record(FROM_AGENT, EventBody::PromptDropped { prompt: prompt.seq }, None).await.unwrap();

    tokio::time::sleep(hub.timers.picks_up_within).await;
    flushed(&live).await;
    assert_eq!(live.status(), SessionStatus::Idle);
    assert_eq!(states_from_the_hub(&hub), 1);
}

/// A client told of an event that then asks for the chat reads the status the event left, since the status is stored
/// with the event, before anyone is told of either. Each turn is a chance for a follower to read between the two.
#[tokio::test]
async fn a_chats_status_is_already_current_when_a_follower_is_told_of_the_event_that_changed_it() {
    const TURNS: usize = 20;
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = hub.live_session(&"s".into()).await.unwrap();
    let (mut following, reader) = (live.subscribe(), hub.clone());
    let (read, mut reads) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok(told) = following.recv().await {
            let LiveItem::Appended { seq, .. } = told.item else { continue };
            let status = reader.session_get("s".into()).await.unwrap().status;
            if read.send((seq, status)).is_err() {
                return;
            }
        }
    });

    let mut heard = Vec::new();
    for _ in 0..TURNS {
        for body in [picked_up(), turn_ended()] {
            let (recorded, _) = live.record(FROM_AGENT, body, None).await.unwrap();
            let (seq, status) = tokio::time::timeout(TIMEOUT, reads.recv()).await.expect("never told").unwrap();
            assert_eq!(seq, recorded.seq, "told of each as it's recorded");
            heard.push(status);
        }
    }

    assert_eq!(heard, [SessionStatus::Running, SessionStatus::Idle].repeat(TURNS), "as each event left it");
}

/// What the worker says of a run the session no longer has reaches nobody.
#[tokio::test]
async fn a_session_carried_on_with_takes_what_its_worker_kept_of_what_the_agent_is_writing() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = carried_on(&hub, &stand_in_worker(&hub), RunId::new(2));
    let mut following = live.subscribe();

    live.send_item(Item::Tail { run: RunId::new(1), tail: writing(RunId::new(1), "replaced") }).await;
    live.send_item(Item::Tail { run: RunId::new(2), tail: writing(RunId::new(2), "Reading the") }).await;
    flushed(&live).await;

    assert_eq!(live.snapshot().tail, writing(RunId::new(2), "Reading the"));
    assert!(matches!(following.try_recv().unwrap().item, LiveItem::Rewritten));
    assert!(following.try_recv().is_err(), "the replaced run's reached nobody");
}
