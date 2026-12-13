use github::PullRequestState;
use protocol::event::{AgentTask, EventBody, ExitReason, NoticeLevel, TaskKind};
use protocol::fixtures::pull_requests_of;
use protocol::model::{OwnPullRequest, Seq, SessionStatus, Workspace};
use protocol::worker::{
    Answer as _, CancelWait, PullRequestWaitUntil, ReadWait, StartPullRequestWait, WaitAnswer, WorkerAsk,
    WorkerRequest, WorkerResponse,
};

use super::super::*;
use crate::hub::Followed;
use crate::hub::tests::{hub_in, hub_on_github, hub_with_worktree};
use crate::store::tests::idle_session;
use crate::store::{SessionChange, StatusChange};

/// A follow of session `s`'s, in workspace `w`, on #7's required checks, as [`hub_in`] makes them, that hasn't ended.
pub(in super::super) fn follow() -> Follow {
    Follow { call: None, ..protocol::fixtures::pull_request_wait("a") }
}

pub(super) async fn ask(
    hub: &Arc<Hub>,
    link: &WorkerLink,
    ask: WorkerAsk,
) -> Result<(Follow, Option<OwnPullRequest>), ApiError> {
    let reply = hub.answer_ask(&"w".into(), link, "s".into(), ask).await?;
    let answer = WaitAnswer::read(reply).unwrap_or_else(|reply| panic!("a wait: {reply:?}"));
    Ok((answer.wait, answer.pull_request))
}

pub(super) fn start(call: &str) -> WorkerAsk {
    WorkerAsk::StartPullRequestWait(StartPullRequestWait {
        pull_requests: pull_requests_of(&protocol::fixtures::pull_request_wait("a")).watch.clone().unwrap().requested,
        until: PullRequestWaitUntil::Merged,
        timeout_seconds: None,
        call: Some(call.into()),
    })
}

pub(super) fn how(follow: &Follow) -> Option<FollowEnd> {
    follow.ended.map(|ended| ended.how)
}

/// It comes with none of the workspace's pull requests, since it carries what it watches.
#[tokio::test]
async fn a_worker_reads_a_follow_with_the_pull_requests_as_last_read_and_only_for_its_own_chat() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.start_follow(follow()).await.unwrap();
    let mut other = idle_session(1);
    other.session.id = "t".into();
    hub.store.insert_session(&other, None).unwrap();
    let link = WorkerLink::unconnected();
    let read = || WorkerAsk::Wait(ReadWait { wait: "a".into() });

    let (follow, pull_request) = ask(&hub, &link, read()).await.unwrap();
    let refused = hub.answer_ask(&"w".into(), &link, "t".into(), read()).await.unwrap_err();

    assert_eq!((follow.id.as_str(), follow.ended, pull_request), ("a", None, None));
    assert_eq!(pull_requests_of(&follow).watch, pull_requests_of(&self::follow()).watch, "as last read");
    assert_eq!(refused.code, ErrorCode::NotFound, "another chat's wait: {refused:?}");
}

#[tokio::test]
async fn cancelling_a_follow_ends_it_once_and_one_that_had_ended_stays_as_it_ended() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    hub.store.start_follow(&follow()).unwrap();
    let (link, cancel) = (WorkerLink::unconnected(), || WorkerAsk::CancelWait(CancelWait { wait: "a".into() }));

    let (cancelled, _) = ask(&hub, &link, cancel()).await.unwrap();
    let (again, _) = ask(&hub, &link, cancel()).await.unwrap();

    assert_eq!(how(&cancelled), Some(FollowEnd::Cancelled));
    assert_eq!(again.ended, cancelled.ended, "ended once");
}

#[tokio::test]
async fn archiving_a_workspace_calls_off_its_follows_before_its_archive_script_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    let waiting_as_the_script_ran = Arc::new(parking_lot::Mutex::new(None));
    let link = WorkerLink::answering({
        let (hub, waiting) = (Arc::downgrade(&hub), waiting_as_the_script_ran.clone());
        move |request| {
            if matches!(request, WorkerRequest::ArchiveScript(_)) {
                let waited_on = hub.upgrade().map(|hub| hub.store.workspaces_with_follows().unwrap());
                *waiting.lock() = waited_on.map(|workspaces| !workspaces.is_empty());
            }
            Some(Ok(WorkerResponse::Ok))
        }
    });
    hub.workers.lock().insert("w".into(), link.clone());
    ask(&hub, &link, start("toolu_1")).await.unwrap();

    hub.workspace_archive("w".into(), true).await.unwrap();

    assert_eq!(*waiting_as_the_script_ran.lock(), Some(false));
}

/// The chat says so when its agent can't be started, and none is started for a chat that was cut off or is held.
#[tokio::test]
async fn a_follow_ending_starts_the_agent_of_a_chat_waiting_on_nothing_else() {
    let cases = [
        (SessionStatus::Background, false, true),
        (SessionStatus::Idle, false, true),
        (SessionStatus::Interrupted, true, false),
        (SessionStatus::Interrupted, false, false),
        (SessionStatus::Idle, true, false),
    ];
    for (status, queue_held, woken) in cases {
        let dir = tempfile::tempdir().unwrap();
        let (hub, pull_requests, _github) = hub_on_github(dir.path()).await;
        pull_requests.set(7, PullRequestState::Open);
        let change =
            SessionChange { status: Some(status.into()), queue_held: Some(queue_held), ..SessionChange::default() };
        let said = EventBody::Notice { level: NoticeLevel::Info, message: "x".into(), subagent: None };
        hub.store.append(&"s".into(), None, &said, None, None, Some(change)).unwrap();
        let starts = Arc::new(parking_lot::Mutex::new(0));
        let link = WorkerLink::answering({
            let starts = starts.clone();
            move |request| {
                if matches!(request, WorkerRequest::AgentStart(_)) {
                    *starts.lock() += 1;
                }
                // Not that it started, so starting fails.
                Some(Ok(crate::hub::tests::taken(&request)))
            }
        });
        hub.workers.lock().insert("w".into(), link.clone());
        ask(&hub, &link, start("toolu_1")).await.unwrap();

        pull_requests.set(7, PullRequestState::Merged);
        hub.workspace_pull_request("w".into()).await.unwrap();
        // Once the wake is done.
        hub.live_session(&"s".into()).await.unwrap().delivered().await;

        assert_eq!(*starts.lock(), usize::from(woken), "{status:?}, held: {queue_held}");
        let events = hub.store.read_events(&"s".into(), Seq::new(1), 100, u64::MAX, false).unwrap();
        let told = events
            .iter()
            .any(|event| matches!(event.body, EventBody::AgentExited { reason: ExitReason::StartFailed, .. }));
        assert_eq!(told, woken, "{status:?}, held: {queue_held}");
    }
}

#[tokio::test]
async fn a_chat_whose_record_lists_only_a_wait_isnt_counted_as_running() {
    for (kind, running) in [(TaskKind::Wait, 0), (TaskKind::Command, 1)] {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_with_worktree(dir.path());
        let task = AgentTask::new("t", kind);
        let listed = EventBody::AgentTasks { tasks: vec![task.clone()], stopped: vec![] };
        let status = StatusChange { background_tasks: Some(vec![task]), ..SessionStatus::Background.into() };
        let change = SessionChange { status: Some(status), ..SessionChange::default() };
        hub.store.append(&"s".into(), None, &listed, None, None, Some(change)).unwrap();

        hub.live_session(&"s".into()).await.unwrap();

        assert_eq!(hub.status().running_sessions, running, "{kind:?}");
    }
}

#[tokio::test]
async fn with_no_client_following_the_hub_only_a_workspace_with_a_follow_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let w = hub.store.get_workspace(&"w".into()).unwrap();
    // One that would come first.
    let other = Workspace { id: "v".into(), name: "other".into(), instance_id: "v".into(), ..w };
    hub.store.insert_workspace(&other, &crate::store::WorkspacePlacement::local_checkout("/repo"), None).unwrap();
    let next = || async { hub.to_read_in_turn().await.first().map(|workspace| workspace.id.clone()) };

    let unwaited = next().await;
    hub.store.start_follow(&follow()).unwrap();
    let waited = next().await;
    let _following = hub.follow([Followed::Hub]);
    let seen = next().await;

    assert_eq!(unwaited, None, "nobody would see it");
    assert_eq!(waited, Some("w".into()), "not the other, which nobody would see either");
    assert_eq!(seen, Some("v".into()), "once a client follows the hub");
}
