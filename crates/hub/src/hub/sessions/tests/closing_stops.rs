//! The stop of the agent a chat had as it closed has a time limit on its worker, from when the stop is sent, which
//! whoever closed the chat doesn't share. A worker that misses it is ended, and one that's only waited for isn't.

use std::sync::Arc;

use protocol::capability::settings::Settings;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{EventBody, ExitReason};
use protocol::model::{AgentKind, Seq, SessionId};
use protocol::prompt::Prompt;
use protocol::worker::WorkerResponse;
use tokio::time::{Instant, timeout};

use super::closing::{
    ToAgent, a_picture, a_worker_slow_to_answer, closing, dropped, is_a_stop, is_a_write, is_open,
    opened_again_and_asked, the_agent_went, to_agent, written,
};
use crate::hub::Hub;
use crate::hub::stand_in_workers::{TIMEOUT, a_chat, a_turn, answering_first, hub_with_stand_in_workers};
use crate::session::{STOP_ANSWERED_WITHIN, STOPPED_WITHIN};

/// How the chat's log says each of its agents went, in order.
fn exits(hub: &Hub, chat: &SessionId) -> Vec<ExitReason> {
    let events = hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap();
    let exits = events.into_iter().filter_map(|event| {
        let EventBody::AgentExited { reason, .. } = event.body else { return None };
        Some(reason)
    });
    exits.collect()
}

/// What the chat's agent was asked up to the stop, in each of these.
const STOPPING: [ToAgent; 3] = [ToAgent::Start, ToAgent::Prompt(Seq::new(1)), ToAgent::Stop];

#[derive(Clone, Copy, Debug)]
enum Unanswered {
    /// The worker is connected and says nothing of the stop.
    InTime,
    /// The worker's link ends with the stop on its way, as when the worker dies.
    AsItsLinkEnds,
}

/// The worker is ended, and with it the agent of every chat in the workspace, which each chat's log says. The chat's
/// next prompt starts a worker and an agent, and the answer the first worker gives late stops neither.
#[tokio::test(start_paused = true)]
async fn a_worker_that_leaves_a_stop_unanswered_is_ended_and_the_chats_next_agent_is_on_another() {
    for how in [Unanswered::InTime, Unanswered::AsItsLinkEnds] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let (workspace, chat) = a_chat(&hub).await;
        let beside =
            hub.session_create(workspace.id.clone(), AgentKind::Claude, Settings::default(), None).await.unwrap();
        a_turn(&hub, &asked, &chat.id, Prompt::new("first"), None).await;
        a_turn(&hub, &asked, &beside.id, Prompt::new("another chat"), None).await;
        let mut stop = Some(a_worker_slow_to_answer(&hub, &asked, &workspace, is_a_stop));
        let link = hub.existing_worker(&workspace.id).unwrap();
        let began = Instant::now();

        let closing = closing(&hub, &chat.id);
        if matches!(how, Unanswered::AsItsLinkEnds) {
            waiting::task::until(TIMEOUT, "the agent to be stopped", || to_agent(&asked, &chat.id) == STOPPING).await;
            // It never will answer, and goes.
            drop(stop.take());
            link.kill();
        }
        let closed = timeout(STOP_ANSWERED_WITHIN * 2, closing).await.expect("closing waited for the worker for ever");
        let waited = began.elapsed();
        let later = opened_again_and_asked(&hub, &chat.id).await;
        let given = || asked.prompts_given(&chat.id).contains(&later);
        waiting::task::until(TIMEOUT, "the next agent to be given the prompt", given).await;
        // The first worker's answer, which nothing waits for by now. The stand-in holds its end of the link open until
        // it has given it, where a worker that's ended has no end to hold.
        if let Some(late) = stop {
            let _ = late.send(Ok(WorkerResponse::Ok));
        }
        let lost = || exits(&hub, &beside.id) == [ExitReason::WorkerLost];
        waiting::task::until(TIMEOUT, "the chat beside it to hear its agent went", lost).await;
        timeout(TIMEOUT, hub.live_session(&chat.id).await.unwrap().delivered()).await.expect("nothing more to hand on");

        assert_eq!(closed.unwrap().map_err(|e| e.code), Err(ErrorCode::Worker), "{how:?}");
        match how {
            Unanswered::InTime => assert!(waited >= STOPPED_WITHIN && waited < STOP_ANSWERED_WITHIN, "{waited:?}"),
            Unanswered::AsItsLinkEnds => assert!(waited < STOPPED_WITHIN, "{waited:?}"),
        }
        assert!(!link.is_open(), "{how:?}");
        let next = hub.existing_worker(&workspace.id).expect("a worker for the next agent");
        assert!(!Arc::ptr_eq(&link, &next) && next.is_open(), "{how:?}");
        assert_eq!(asked.workers_started(), 2, "{how:?}");
        let then = [ToAgent::Start, ToAgent::Prompt(later)];
        assert_eq!(to_agent(&asked, &chat.id), [STOPPING.as_slice(), &then].concat(), "{how:?}");
        assert_eq!(dropped(&hub, &chat.id), [], "{how:?}");
        assert_eq!(exits(&hub, &chat.id), [ExitReason::WorkerLost], "{how:?}");
        assert!(is_open(&hub, &chat.id));
    }
}

/// The chat's prompt carries a picture its worker is still writing as the chat closes, so the stop isn't sent. Whoever
/// closed the chat stops waiting, and the worker, which was never asked to stop anything, is left as it is.
#[tokio::test(start_paused = true)]
async fn a_stop_that_waits_behind_a_file_on_its_way_costs_its_worker_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    let run = a_turn(&hub, &asked, &chat.id, Prompt::new("first"), None).await.run;
    let shot = a_picture(&hub, &chat.id).await;
    let write = a_worker_slow_to_answer(&hub, &asked, &workspace, is_a_write);
    let carrying = Prompt::carrying("look", vec![shot]);
    let (on_its_way, _) = hub.session_prompt(chat.id.clone(), None, carrying, None).await.unwrap();
    let writes = || asked.requests(|request| is_a_write(request).then_some(())).len();
    waiting::task::until(TIMEOUT, "the prompt's file to be on its way", || writes() == 1).await;
    let link = hub.existing_worker(&workspace.id).unwrap();
    let began = Instant::now();

    let closed = timeout(STOP_ANSWERED_WITHIN * 2, hub.session_close(chat.id.clone())).await;
    let waited = began.elapsed();
    let stopped = || to_agent(&asked, &chat.id).contains(&ToAgent::Stop);
    let sent_before_the_file = waiting::task::up_to(STOPPED_WITHIN * 10, stopped).await;
    let left_alone = link.is_open() && asked.workers_started() == 1;
    write.send(Ok(written(&workspace))).unwrap();
    waiting::task::until(TIMEOUT, "the agent to be stopped", stopped).await;
    the_agent_went(&hub, &chat.id, run).await;
    let later = opened_again_and_asked(&hub, &chat.id).await;
    let given = || asked.prompts_given(&chat.id).contains(&later);
    waiting::task::until(TIMEOUT, "the next agent to be given the prompt", given).await;

    let closed = closed.expect("closing waited for the file");
    assert_eq!(closed.map(drop).map_err(|e| e.code), Err(ErrorCode::Worker));
    assert!(waited >= STOP_ANSWERED_WITHIN, "{waited:?}");
    assert!(!sent_before_the_file);
    assert!(left_alone, "the worker was ended for a stop it was never sent");
    assert!(link.is_open() && asked.workers_started() == 1);
    let then = [ToAgent::Start, ToAgent::Prompt(later)];
    assert_eq!(to_agent(&asked, &chat.id), [STOPPING.as_slice(), &then].concat());
    assert_eq!(dropped(&hub, &chat.id), [on_its_way]);
    assert_eq!(exits(&hub, &chat.id), [ExitReason::Requested]);
}

/// The worker answers the stop, and what the agent said last, its exit among it, takes a while to come. The worker
/// answered, so it's left as it is, and what's asked next waits for the exit, which leaves the chat no agent, and is
/// then the next agent's.
#[tokio::test(start_paused = true)]
async fn a_stopped_agent_whose_exit_is_slow_to_come_keeps_its_worker_and_what_is_asked_next_waits_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    let run = a_turn(&hub, &asked, &chat.id, Prompt::new("first"), None).await.run;
    let link = hub.existing_worker(&workspace.id).unwrap();

    hub.session_close(chat.id.clone()).await.unwrap();
    let later = opened_again_and_asked(&hub, &chat.id).await;
    let asked_more = || to_agent(&asked, &chat.id).len() > STOPPING.len();
    let before_the_exit = waiting::task::up_to(STOPPED_WITHIN / 2, asked_more).await;
    let left_alone = link.is_open() && asked.workers_started() == 1;
    the_agent_went(&hub, &chat.id, run).await;
    let given = || asked.prompts_given(&chat.id).contains(&later);
    waiting::task::until(TIMEOUT, "the next agent to be given the prompt", given).await;

    assert!(!before_the_exit, "{:?}", to_agent(&asked, &chat.id));
    assert!(left_alone, "the worker was ended for an exit that hadn't been heard");
    let then = [ToAgent::Start, ToAgent::Prompt(later)];
    assert_eq!(to_agent(&asked, &chat.id), [STOPPING.as_slice(), &then].concat());
    assert_eq!(dropped(&hub, &chat.id), []);
    assert_eq!(exits(&hub, &chat.id), [ExitReason::Requested]);
}

/// A worker that refuses the stop has stopped nothing, so the chat has its agent yet, which is given what's asked once
/// the chat is opened again.
#[tokio::test]
async fn a_stop_its_worker_refuses_leaves_the_chat_its_agent() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    a_turn(&hub, &asked, &chat.id, Prompt::new("first"), None).await;
    let refused = || Err(ApiError::new(ErrorCode::Conflict, "not now"));
    answering_first(&hub, &workspace.id, &asked, move |request| is_a_stop(request).then(refused));

    let closed = hub.session_close(chat.id.clone()).await;
    let later = opened_again_and_asked(&hub, &chat.id).await;
    let given = || asked.prompts_given(&chat.id).contains(&later);
    waiting::task::until(TIMEOUT, "the agent to be given the prompt", given).await;

    assert_eq!(closed.map(drop).map_err(|e| e.code), Err(ErrorCode::Conflict));
    assert_eq!(to_agent(&asked, &chat.id), [STOPPING.as_slice(), &[ToAgent::Prompt(later)]].concat());
    assert_eq!(dropped(&hub, &chat.id), []);
    assert_eq!(exits(&hub, &chat.id), []);
    assert_eq!(asked.workers_started(), 1);
}

/// The chat is closed, opened, sent a prompt, closed and opened again, all while its agent is still stopping. The
/// second close withdraws the prompt sent before it, and the one sent last is the next agent's.
#[tokio::test]
async fn a_chat_closed_and_opened_twice_as_its_agent_stops_hands_on_only_what_was_asked_last() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    let run = a_turn(&hub, &asked, &chat.id, Prompt::new("first"), None).await.run;
    let stop = a_worker_slow_to_answer(&hub, &asked, &workspace, is_a_stop);

    let first = closing(&hub, &chat.id);
    waiting::task::until(TIMEOUT, "the agent to be stopped", || to_agent(&asked, &chat.id) == STOPPING).await;
    let withdrawn = opened_again_and_asked(&hub, &chat.id).await;
    let second = closing(&hub, &chat.id);
    waiting::task::until(TIMEOUT, "the chat to be closed again", || !is_open(&hub, &chat.id)).await;
    let last = opened_again_and_asked(&hub, &chat.id).await;
    the_agent_went(&hub, &chat.id, run).await;
    stop.send(Ok(WorkerResponse::Ok)).unwrap();
    let given = || asked.prompts_given(&chat.id).contains(&last);
    waiting::task::until(TIMEOUT, "the next agent to be given the prompt", given).await;
    timeout(TIMEOUT, first).await.expect("the first close ended").unwrap().unwrap();
    timeout(TIMEOUT, second).await.expect("the second close ended").unwrap().unwrap();

    // The second close asks the worker to stop the chat's agent too, and by then it has none.
    let then = [ToAgent::Stop, ToAgent::Start, ToAgent::Prompt(last)];
    assert_eq!(to_agent(&asked, &chat.id), [STOPPING.as_slice(), &then].concat());
    assert_eq!(dropped(&hub, &chat.id), [withdrawn]);
    assert_eq!(exits(&hub, &chat.id), [ExitReason::Requested]);
    assert!(is_open(&hub, &chat.id));
}
