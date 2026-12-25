use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Waker};

use parking_lot::Mutex;
use protocol::capability::turns::{Cancel, CancelStops, GoalStatus, GoalTarget};
use protocol::capability::{Claimed, Control};
use protocol::client::ErrorCode;
use protocol::client::agent::GoalChange;
use protocol::model::AgentKind;
use protocol::prompt::Prompt;
use protocol::worker::{AgentStarted, WorkerRequest, WorkerResponse};
use tokio::sync::oneshot;
use waiting::task::for_signal;

use super::reconnecting::{Answered, Worker};
use crate::hub::Hub;
use crate::hub::tests::{claimed, described, hub_describing, hub_with_worktree, serving, taken};
use crate::session::LiveSession;
use crate::session::commands::CAPACITY;
use crate::store::tests::hold_reader;
use crate::worker_link::{Answer, WorkerLink};

pub(super) fn pause() -> GoalChange {
    let target = GoalTarget { created_at: Some(1), objective: "Build".into(), status: GoalStatus::Active };
    GoalChange::Pause { target }
}

pub(super) fn pending<T: std::fmt::Debug>(call: Pin<&mut impl Future<Output = T>>) {
    let result = call.poll(&mut Context::from_waker(Waker::noop()));
    assert!(result.is_pending(), "{result:?}");
}

/// The worker holds the first control until the test supplies its reply.
pub(super) async fn running(
    dir: &Path,
) -> (Arc<Hub>, Arc<LiveSession>, Arc<Mutex<Vec<String>>>, oneshot::Sender<Answered>) {
    let hub = hub_with_worktree(dir);
    let live = hub.live_session(&"s".into()).await.unwrap();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let observed = asked.clone();
    let (reply, held) = oneshot::channel();
    let held = Mutex::new(Some(held));
    let link = WorkerLink::answering_in_time(move |request| {
        let response = if let WorkerRequest::AgentStart(spec) = request {
            let mut claims = claimed();
            claims.approvals.requests =
                Some(protocol::capability::approvals::Requests { parts: Vec::new(), kept: Vec::new() });
            claims.turns.goals = Some(Claimed {});
            claims.turns.cancel = Some(Cancel { stops: CancelStops::Nothing });
            WorkerResponse::AgentStarted(AgentStarted {
                pid: 7,
                run: spec.run,
                already_running: false,
                capabilities: Box::new(claims),
            })
        } else if let WorkerRequest::AgentControl(request) = request {
            let name = if let Control::Prompt { prompt, .. } = request.control {
                prompt.text
            } else if let Control::Decide { approval, .. } = request.control {
                approval.to_string()
            } else if matches!(request.control, Control::PauseGoal { .. }) {
                "Pause".into()
            } else {
                assert!(matches!(request.control, Control::Cancel));
                "Stop".into()
            };
            observed.lock().push(name);
            if let Some(held) = held.lock().take() {
                return Some(Answer::Later(held));
            }
            WorkerResponse::Ok
        } else {
            taken(&request)
        };
        Some(Answer::Now(Ok(response)))
    });
    serving(&hub, &link);
    live.ensure_agent().await.unwrap();
    (hub, live, asked, reply)
}

#[tokio::test]
async fn pause_waits_for_preparation_even_when_the_first_send_fails() {
    for missing in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, live, asked, reply) = running(dir.path()).await;
        reply.send(Ok(WorkerResponse::Ok)).unwrap();
        let files = if missing { vec!["missing".into()] } else { vec![] };
        let mut a = std::pin::pin!(hub.session_prompt(live.id.clone(), None, Prompt::carrying("A", files), None));
        let mut goal = std::pin::pin!(hub.session_goal(live.id.clone(), pause()));
        let mut b = std::pin::pin!(hub.session_prompt(live.id.clone(), None, Prompt::new("B"), None));
        {
            let _attachments = hold_reader(hub.store());
            pending(a.as_mut());
            pending(goal.as_mut());
            pending(b.as_mut());
            assert!(live.recording.try_lock().is_ok());
        }
        let (last, paused, first) =
            for_signal("submissions to settle", async { tokio::join!(biased; b, goal, a) }).await;
        assert_eq!(first.err().map(|e| e.code), missing.then_some(ErrorCode::NotFound));
        paused.unwrap();
        last.unwrap();
        live.delivered().await;
        let expected = if missing { vec!["Pause", "B"] } else { vec!["A", "Pause", "B"] };
        assert_eq!(*asked.lock(), expected);
    }
}

#[tokio::test]
async fn a_stalled_prompt_leaves_room_to_record_but_never_lets_pause_pass() {
    for stop in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, live, asked, reply) = running(dir.path()).await;
        hub.session_prompt(live.id.clone(), None, Prompt::new("A"), None).await.unwrap();
        waiting::task::wait("worker holding A", || !asked.lock().is_empty()).await;
        let mut goal = std::pin::pin!(hub.session_goal(live.id.clone(), pause()));
        pending(goal.as_mut());
        let b = hub.session_prompt(live.id.clone(), Some("B".into()), Prompt::new("B"), None);
        let (seq, duplicate) = for_signal("B recorded during A", b).await.unwrap();
        assert!(!duplicate);
        assert_eq!(hub.store().sent_at(&live.id, &"B".into()).unwrap(), Some(seq));
        assert_eq!(*asked.lock(), ["A"]);

        if stop {
            for _ in 3..CAPACITY {
                pending(std::pin::pin!(hub.session_goal(live.id.clone(), pause())));
            }
            let preparing = live.submitting.lock().await;
            let duplicate = hub.session_prompt(live.id.clone(), Some("B".into()), Prompt::new("B"), None);
            assert_eq!(for_signal("recorded B at capacity", duplicate).await.unwrap(), (seq, true));
            drop(preparing);
            let mut stopped = live.stops.subscribe();
            let mut cancel = std::pin::pin!(hub.session_cancel(live.id.clone()));
            pending(cancel.as_mut());
            assert!(stopped.has_changed().unwrap());
            for_signal("Stop takes back B", async {
                let release = async {
                    stopped.changed().await.unwrap();
                    waiting::task::wait("Stop holds the queue", || live.state.lock().progress.queue.is_held()).await;
                    reply.send(Ok(WorkerResponse::Ok)).unwrap();
                };
                tokio::join!(cancel, release).0.unwrap();
            })
            .await;
            assert_eq!(goal.await.unwrap_err().code, ErrorCode::Conflict);
        } else {
            reply.send(Ok(WorkerResponse::Ok)).unwrap();
            goal.await.unwrap();
        }
        live.delivered().await;
        let expected = if stop { vec!["A", "Stop"] } else { vec!["A", "Pause", "B"] };
        assert_eq!(*asked.lock(), expected);
    }
}

#[tokio::test]
async fn a_full_chat_counts_the_active_call_and_keeps_only_admitted_attempts() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, live, asked, reply) = running(dir.path()).await;
    let other = hub
        .session_create("w".into(), AgentKind::Claude, protocol::capability::settings::Settings::default(), None)
        .await
        .unwrap();
    hub.live_session(&other.id).await.unwrap().ensure_agent().await.unwrap();
    let goal = || hub.session_goal(live.id.clone(), pause());
    pending(std::pin::pin!(goal()));
    waiting::task::wait("first control at worker", || !asked.lock().is_empty()).await;
    for _ in 1..CAPACITY {
        pending(std::pin::pin!(goal()));
    }
    assert_eq!(for_signal("excess refused", goal()).await.unwrap_err().code, ErrorCode::Conflict);
    let excess = hub.session_prompt(live.id.clone(), Some("x".into()), Prompt::new("excess"), None);
    assert_eq!(excess.await.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(hub.store().sent_at(&live.id, &"x".into()).unwrap(), None);
    for_signal("other chat", hub.session_goal(other.id, pause())).await.unwrap();
    assert_eq!(*asked.lock(), ["Pause", "Pause"]);

    reply.send(Ok(WorkerResponse::Ok)).unwrap();
    for_signal("drain", live.delivered()).await;
    assert_eq!(asked.lock().len(), CAPACITY + 1);
    goal().await.unwrap();
    assert_eq!(asked.lock().len(), CAPACITY + 2);
}

#[tokio::test]
async fn an_unconfirmed_goal_is_never_resent() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, live, asked, reply) = running(dir.path()).await;
    reply.send(Ok(WorkerResponse::AgentNotRunning)).unwrap();
    assert_eq!(hub.session_goal(live.id.clone(), pause()).await.unwrap_err().code, ErrorCode::Conflict);
    live.delivered().await;
    assert_eq!(*asked.lock(), ["Pause"]);
}

#[tokio::test]
async fn ending_the_session_releases_active_and_queued_callers() {
    let dir = tempfile::tempdir().unwrap();
    let (_hub, live, asked, _reply) = running(dir.path()).await;
    let mut first = std::pin::pin!(live.goal(pause()));
    let mut second = std::pin::pin!(live.goal(pause()));
    pending(first.as_mut());
    waiting::task::wait("first control at worker", || !asked.lock().is_empty()).await;
    pending(second.as_mut());
    live.end().await;
    for_signal("delivery shutdown", async {
        assert!(first.await.is_err());
        assert!(second.await.is_err());
        assert!(live.goal(pause()).await.is_err());
    })
    .await;
    assert_eq!(*asked.lock(), ["Pause"]);
}

#[tokio::test]
async fn stop_during_a_goal_launch_tracks_the_run_without_sending_the_goal() {
    let dir = tempfile::tempdir().unwrap();
    let mut agent = described();
    agent.capabilities.turns.goals = Some(Claimed {});
    agent.capabilities.turns.cancel = Some(Cancel { stops: CancelStops::Nothing });
    let hub = hub_describing(dir.path(), vec![agent.clone()]);
    hub.store().workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
    let worker = Worker::serving(&hub, agent.capabilities, || Ok(WorkerResponse::Ok)).await;
    let live = hub.live_session(&"s".into()).await.unwrap();
    let (release, launch) = oneshot::channel();
    *worker.next_start.lock() = Some(launch);
    let mut goal = std::pin::pin!(live.goal(pause()));
    pending(goal.as_mut());
    waiting::task::wait("worker gets launch", || worker.next_start.lock().is_none()).await;
    let before = worker.told().len();
    let mut stop = std::pin::pin!(hub.session_cancel(live.id.clone()));
    pending(stop.as_mut());
    release.send(()).unwrap();
    for_signal("Stop after launch", stop).await.unwrap();
    assert_eq!(goal.await.unwrap_err().code, ErrorCode::Conflict);
    assert!(live.agent_running());
    assert_eq!(worker.told()[before..], ["Stop"]);
}

#[tokio::test]
async fn untaken_prompts_stay_bounded_after_handoff() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, live, asked, reply) = running(dir.path()).await;
    reply.send(Ok(WorkerResponse::Ok)).unwrap();
    let send = |id: usize| hub.session_prompt(live.id.clone(), Some(id.to_string().into()), Prompt::new("A"), None);
    let first = send(0).await.unwrap().0;
    for i in 1..CAPACITY {
        send(i).await.unwrap();
    }
    live.delivered().await;
    assert_eq!(send(CAPACITY).await.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(send(0).await.unwrap(), (first, true));
    live.drop_if_untaken(first).await;
    send(CAPACITY).await.unwrap();
    live.delivered().await;
    assert_eq!(asked.lock().len(), CAPACITY + 1);
}

#[tokio::test]
async fn automatic_answers_survive_saturation_and_reconnect_only_recovers_the_original_request() {
    use protocol::event::EventBody;
    use protocol::fixtures::{allow_once, approval_request, to_run};

    use crate::session::Origin;

    let dir = tempfile::tempdir().unwrap();
    let (hub, live, asked, reply) = running(dir.path()).await;
    let run = super::launching::current_run(&live);
    let before = live.last_seq();
    for _ in 0..CAPACITY {
        pending(std::pin::pin!(live.goal(pause())));
    }
    waiting::task::wait("first control at worker", || !asked.lock().is_empty()).await;
    let origin = Origin::Run { run, current: true, numbered: None, timing: None };
    for id in ["one", "two", "three"] {
        let request = approval_request(id, to_run("ls")).into();
        let answer = EventBody::ApprovalResolved {
            approval_id: id.into(),
            decision: Some(Box::new(allow_once())),
            by_setting: true,
        };
        live.record_answered(origin, (request, None), answer).await.unwrap();
    }
    assert_eq!(*asked.lock(), ["Pause"]);
    reply.send(Ok(WorkerResponse::Ok)).unwrap();
    live.delivered().await;
    assert_eq!(asked.lock()[CAPACITY..], ["one", "two", "three"]);
    let id = "one".into();
    let read = |run, through| hub.store().recorded_answer(&live.id, &id, run, through).unwrap();
    assert!(read(run, before).is_none());
    assert!(read(run, live.last_seq()).is_some());
    assert!(read(protocol::model::RunId::new(run.get() + 1), live.last_seq()).is_none());
    live.record(origin, approval_request("one", to_run("pwd")).into(), None).await.unwrap();
    assert!(read(run, live.last_seq()).is_none());
}
