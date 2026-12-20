use protocol::model::Session;

use super::*;

fn kept_across_a_restart(hub: &Hub, follow: &Follow) -> Session {
    kept_with_its_queue(hub, follow, None)
}

fn kept_with_its_queue(hub: &Hub, follow: &Follow, held: Option<bool>) -> Session {
    hub.store.start_follow(follow).unwrap();
    let task = AgentTask::new("t", TaskKind::Wait);
    let listed = EventBody::AgentTasks { tasks: vec![task.clone()], stopped: vec![] };
    let status = StatusChange { background_tasks: Some(vec![task]), ..SessionStatus::Background.into() };
    let change = SessionChange { status: Some(status), queue_held: held, ..SessionChange::default() };
    hub.store.append(&"s".into(), None, &listed, None, None, Some(change)).unwrap();
    hub.store.get_session(&"s".into()).unwrap().session
}

fn at_rest(session: &Session) -> (SessionStatus, usize) {
    (session.status, session.background_tasks.len())
}

#[tokio::test]
async fn calling_off_the_follow_of_a_chat_with_no_agent_running_leaves_it_idle() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    kept_across_a_restart(&hub, &follow());

    let called_off = hub.session_call_off_wait("s".into(), "a".into()).await.unwrap();
    let again = hub.session_call_off_wait("s".into(), "a".into()).await.unwrap();

    assert_eq!(at_rest(&called_off), (SessionStatus::Idle, 0));
    assert_eq!(how(&hub.store.follow(&"a".into()).unwrap()), Some(FollowEnd::CalledOffByPerson));
    assert_eq!(again.last_seq, called_off.last_seq, "nothing more was recorded");
}

/// Its follow has ended, but with no agent running, nothing took its wait off the chat's list, as when starting the
/// agent to hear of it failed. Stop takes it off, with nothing left to call off.
#[tokio::test]
async fn calling_off_a_follow_that_has_ended_still_takes_it_off_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    kept_across_a_restart(&hub, &follow());
    hub.store.end_follow(&"a".into(), FollowEnded { at_ms: 2, how: FollowEnd::Merged }).unwrap();

    let called_off = hub.session_call_off_wait("s".into(), "a".into()).await.unwrap();

    assert_eq!(at_rest(&called_off), (SessionStatus::Idle, 0));
    assert_eq!(how(&hub.store.follow(&"a".into()).unwrap()), Some(FollowEnd::Merged), "as it ended");
}

/// The open one stays listed, since its line is the CLI's copy of it.
#[tokio::test]
async fn calling_off_a_follow_that_isnt_open_leaves_the_one_that_is() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    kept_across_a_restart(&hub, &follow());

    let called_off = hub.session_call_off_wait("s".into(), "an older one".into()).await.unwrap();

    assert_eq!(at_rest(&called_off), (SessionStatus::Background, 1));
    assert_eq!(called_off.follows.first().map(|follow| follow.id.clone()), Some("a".into()));
}

/// Its agent isn't started to hear until the person prompts it, so its wait comes off its list rather than keep the
/// machine awake.
#[tokio::test]
async fn a_follow_that_ends_with_nobody_to_hear_until_the_next_prompt_comes_off_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = hub_on_github(dir.path()).await;
    pull_requests.set(7, PullRequestState::Open);
    taking_worker(&hub);
    kept_with_its_queue(&hub, &follow(), Some(true));
    let session = hub.live_session(&"s".into()).await.unwrap();

    pull_requests.set(7, PullRequestState::Merged);
    hub.workspace_pull_request("w".into()).await.unwrap();
    // Once the wake is done.
    session.delivered().await;

    let left = hub.store.get_session(&"s".into()).unwrap().session;
    assert_eq!((at_rest(&left), left.queue_held, session.agent_running()), ((SessionStatus::Idle, 0), true, false));
}

#[tokio::test]
async fn a_chat_with_no_agent_running_goes_idle_as_closing_it_or_archiving_its_workspace_ends_its_follow() {
    for archiving in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_with_worktree(dir.path());
        taking_worker(&hub);
        kept_across_a_restart(&hub, &follow());
        hub.live_session(&"s".into()).await.unwrap();

        if archiving {
            hub.workspace_archive("w".into(), true).await.unwrap();
        } else {
            hub.session_close("s".into()).await.unwrap();
        }

        let session = hub.store.get_session(&"s".into()).unwrap().session;
        assert_eq!(at_rest(&session), (SessionStatus::Idle, 0), "archiving: {archiving}");
        assert!(!hub.status().keeping_awake, "archiving: {archiving}");
    }
}
