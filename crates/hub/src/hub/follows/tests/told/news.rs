use github::PullRequestState;
use protocol::model::{AgentKind, Follow, FollowEnd, FollowNews, PullRequestNumber, Workspace, WorkspaceStatus};
use protocol::worker::PullRequestWaitUntil;

use super::following::{Following, asked, news, news_sent};
use crate::hub::stand_in_workers::TIMEOUT;
use crate::store::{PendingStart, StartRecorded, Told};

fn number(number: u64) -> PullRequestNumber {
    PullRequestNumber::try_from(number).unwrap()
}

fn none() -> Vec<String> {
    Vec::new()
}

/// What it told is kept with it, so the read after the restart, which finds what the last one did, tells nothing.
#[tokio::test]
async fn an_agent_following_a_pull_request_through_a_failing_check_until_it_passes_hears_each_once_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let follow = following.start("toolu_1", PullRequestWaitUntil::RequiredChecks).await;
    following.read().await;
    let running = following.hears().await;
    following.github.set(7, PullRequestState::Failed);
    following.read().await;
    let failed = following.hears().await;
    following.read().await;
    let failed_again = following.hears().await;

    let following = following.restarted(dir.path()).await;
    following.read().await;
    let after_the_restart = following.hears().await;
    following.github.set(7, PullRequestState::Passed);
    following.read().await;
    let passed = following.hears().await;

    assert_eq!((follow.ended, &running), (None, &none()), "open, with nothing told of the check running");
    assert_eq!((failed, failed_again), (vec![news(&follow, 1)], none()));
    assert_eq!((after_the_restart, passed), (none(), vec![news(&follow, 2)]));
    let id = follow.id.as_str();
    let told = [
        format!("#7's checks failed: checks (follow {id})."),
        format!("The required checks passed on #7, which ended follow {id}."),
    ];
    assert_eq!(following.said(), told, "each once, in the chat");
    assert_eq!(following.follow(&follow).ended.map(|ended| ended.how), Some(FollowEnd::ChecksPassed));
}

/// A hub can go away between the judging's commit, which queues the news, and sending it. That leaves the chat's queue
/// ready, which the next hub sends as it starts.
#[tokio::test]
async fn news_a_hub_queued_and_didnt_send_is_sent_by_the_next_as_it_starts() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let follow = following.start("toolu_1", PullRequestWaitUntil::RequiredChecks).await;
    let failed = FollowNews::ChecksFailed { pull_request: number(7), checks: vec!["checks".into()] };
    let prompt = crate::store::news_prompt(&follow, &mut Told::default(), failed);
    following.hub.store.queue_prompt(&following.chat, &prompt).unwrap();

    let following = following.restarted(dir.path()).await;
    following.hub.start_queues().await;
    following.caught_up().await;

    assert_eq!(following.hears().await, [news(&follow, 1)]);
}

/// The chat's agent started `w-lisbon`, which is being made, and follows it through the chat's queue.
fn started_lisbon(following: &Following) -> (Workspace, Follow) {
    let store = &following.hub.store;
    let workspace = Workspace {
        id: "w-lisbon".into(),
        instance_id: "w-lisbon".into(),
        name: "lisbon".into(),
        branch: "lisbon".into(),
        status: WorkspaceStatus::Creating,
        port_base: store.next_port_base().unwrap(),
        ..store.get_workspace(&following.workspace).unwrap()
    };
    let follow = Follow {
        session_id: following.chat.clone(),
        workspace_id: following.workspace.clone(),
        ..protocol::fixtures::start_follow("f-lisbon", "w-lisbon")
    };
    let start = PendingStart {
        follow_chat: false,
        follow: follow.id.clone(),
        prompt: "Make the build faster".into(),
        files: Vec::new(),
        agent: AgentKind::Claude,
        model: None,
        speed: None,
        origin: None,
        effort: None,
        mode: None,
        session: None,
    };
    let placement = store.workspace_placement(&following.workspace).unwrap();
    let recorded = store.record_start(&workspace, &placement, &start, &follow, &"toolu_lisbon".into()).unwrap();
    let Some(StartRecorded::Started { workspace, follow }) = recorded else { panic!("not started: {recorded:?}") };
    (*workspace, follow)
}

/// A hub that goes away while making the workspace an agent started leaves it being made, which the next deletes as it
/// starts, and tells the agent as it serves.
#[tokio::test]
async fn a_start_a_hub_was_making_as_it_went_is_told_cut_off_by_the_next_as_it_starts() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let (_, follow) = started_lisbon(&following);

    let following = following.restarted(dir.path()).await;
    // As the next hub's recovery does, before it serves.
    following.hub.store.take_unfinished_workspaces().unwrap();
    following.hub.start_queues().await;
    following.caught_up().await;

    assert_eq!(following.hears().await, [news(&follow, 1)]);
    let said = "Roundhouse restarted while making roundhouse://workspace/w-lisbon, so it's gone, which ended \
                follow f-lisbon.";
    assert_eq!(following.said(), [said]);
}

/// The end is sent as soon as it's committed, as any follow's news is, with nothing else asking the chat to send its
/// queue.
#[tokio::test]
async fn a_start_whose_making_failed_is_told_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let (workspace, follow) = started_lisbon(&following);
    let provider = following.hub.provider(&workspace.provider).unwrap();

    following.hub.discard_workspace(&workspace, provider.as_ref(), "couldn't find origin/nope").await;
    let sent = || news_sent(&following.log()).next().is_some();
    waiting::task::until(TIMEOUT, "the news to be sent", sent).await;

    assert_eq!(following.hears().await, [news(&follow, 1)]);
    let said = "Roundhouse couldn't make roundhouse://workspace/w-lisbon: couldn't find origin/nope, which ended \
                follow f-lisbon.";
    assert_eq!(following.said(), [said]);
}

/// What its pull requests have as it starts is said in the answer to its start, and as they have it now to the same ask
/// again, and none of it is told.
#[tokio::test]
async fn the_answer_to_a_follows_start_says_the_problems_its_pull_requests_have_already_which_arent_told() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    following.github.set(7, PullRequestState::Failed);

    let answer = following.answer(asked("toolu_1", PullRequestWaitUntil::RequiredChecks)).await;
    let again = following.answer(asked("toolu_1", PullRequestWaitUntil::RequiredChecks)).await;
    following.read().await;

    let failed = FollowNews::ChecksFailed { pull_request: number(7), checks: vec!["checks".into()] };
    assert_eq!((answer.already, again.already), (vec![failed.clone()], vec![failed]));
    assert_eq!(again.follow.id, answer.follow.id, "asked again");
    assert_eq!(following.hears().await, none());
}
