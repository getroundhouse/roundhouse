use github::PullRequestState;
use protocol::capability::approvals::Requests;
use protocol::capability::{Capabilities, Control};
use protocol::event::EventBody;
use protocol::fixtures::{allow_once, approval_request, started_claiming, to_run};
use protocol::model::{FollowEnd, ToldBy};
use protocol::prompt::Prompt;
use protocol::worker::{Answer as _, Ask as _, PullRequestWaitUntil, StartPullRequestWait, WaitAnswer, WorkerRequest};

use super::following::{Following, news, news_sent, seven};
use crate::hub::stand_in_workers::{TIMEOUT, opened, the_agent_says};

/// An agent may refuse a prompt while it waits on the person, so the news waits for their answer, and follows it.
#[tokio::test]
async fn news_waits_for_the_persons_answer_to_what_the_agent_asked_and_comes_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let (hub, asked, chat) = (&following.hub, &following.asked, &following.chat);
    let follow = following.start("toolu_1", PullRequestWaitUntil::RequiredChecks).await;
    let (working, _) = hub.session_prompt(chat.clone(), None, Prompt::new("work"), None).await.unwrap();
    waiting::task::until(TIMEOUT, "the prompt to be given", || asked.prompts_given(chat).contains(&working)).await;
    let launched = asked.launches(chat).pop().unwrap();
    let mut claims = Capabilities::default();
    claims.approvals.requests = Some(Requests { parts: Vec::new(), kept: Vec::new() });
    let asking = [
        opened(&launched.start),
        EventBody::PromptTaken { prompt: working },
        started_claiming(claims),
        approval_request("q", to_run("ls")).into(),
    ];
    the_agent_says(hub, asked, chat, asking).await;

    following.github.set(7, PullRequestState::Failed);
    following.read().await;
    let (given_meanwhile, queued_meanwhile) = (asked.prompts_given(chat), following.queued());
    hub.session_decide(chat.clone(), "q".into(), allow_once()).await.unwrap();
    following.caught_up().await;
    let sent = following.given_untaken().await;

    assert_eq!((given_meanwhile, queued_meanwhile), (vec![working], vec![news(&follow, 1)]), "held");
    let [(told, id)] = &sent[..] else { panic!("sent once answered: {sent:?}") };
    assert_eq!(id, &news(&follow, 1));
    let order = asked.requests(|request| {
        let WorkerRequest::AgentControl(sent) = request else { return None };
        if matches!(sent.control, Control::Decide { .. }) {
            return Some("the answer");
        }
        let Control::Prompt { seq, prompt, .. } = &sent.control else { return None };
        if seq != told {
            return None;
        }
        let body: serde_json::Value = serde_json::from_str(&prompt.text).unwrap();
        assert_eq!(body["from"], "roundhouse");
        assert_eq!(body["happened"], "checks_failed");
        assert_eq!(body["ended"], false);
        assert_eq!(body["pull_request"], 7);
        assert_eq!(body["follow"], protocol::link::Link::Follow(follow.id.clone()).to_string());
        Some("the news")
    });
    assert_eq!(order, ["the answer", "the news"]);
}

/// Only the person moves when they were last active, which orders the workspaces, and news is the hub's.
#[tokio::test]
async fn news_moves_nothing_of_when_the_person_was_last_active() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let active = || following.hub.store.get_workspace(&following.workspace).unwrap().user_active_at_ms;
    following.start("toolu_1", PullRequestWaitUntil::RequiredChecks).await;
    let before = active();

    following.github.set(7, PullRequestState::Failed);
    following.read().await;
    let heard = following.hears().await;
    let after_the_news = active();
    following.hub.session_prompt(following.chat.clone(), None, Prompt::new("next"), None).await.unwrap();

    assert_eq!(heard.len(), 1);
    assert_eq!(after_the_news, before);
    assert_ne!(active(), before, "as the person's own prompt does");
}

/// An agent whose CLI hears through its task waits as it did: the failure ends the follow, and the agent is woken to
/// hear it from its task, with nothing told through the queue.
#[tokio::test]
async fn a_follow_told_by_its_task_ends_at_the_failure_and_queues_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let following = Following::new(dir.path()).await;
    let until = PullRequestWaitUntil::RequiredChecks;
    let waiting =
        StartPullRequestWait { pull_requests: seven(), until, timeout_seconds: None, call: Some("toolu_1".into()) };
    let started = WaitAnswer::read(following.ask(waiting.into_ask()).await.unwrap()).unwrap().wait;

    following.github.set(7, PullRequestState::Failed);
    following.read().await;
    let woken = || following.asked.launches(&following.chat).len() == 1;
    waiting::task::until(TIMEOUT, "its agent to be woken", woken).await;

    let ended = following.follow(&started);
    assert_eq!((ended.told_by, ended.ended.map(|ended| ended.how)), (ToldBy::Task, Some(FollowEnd::ChecksFailed)));
    assert_eq!((following.queued(), news_sent(&following.log()).count()), (Vec::<String>::new(), 0));
}
