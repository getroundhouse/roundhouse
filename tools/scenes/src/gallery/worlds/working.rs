use protocol::attachment::{Attachment, MediaType};
use protocol::capability::settings::{Effort, Speed};
use protocol::event::EventBody;
use protocol::fixtures::events::{first_turn, mcp, mcp_said, user_prompt};
use protocol::fixtures::{observed, pull_requests_of_mut};
use protocol::model::{
    AgentKind, CheckState, Follow, FollowUntil, ModelName, OwnPullRequest, PullRequest, PullRequestNumber,
    PullRequestSelection, QueueState, QueuedCompaction, QueuedPrompt, SessionId, SessionStatus, WaitRead, WorkspaceId,
};
use protocol::prompt::{ModelSelection, Prompt, PromptFrom};
use spec_screens::{chats, directed_chats, follow_chats};
use test_hub::{GithubAnswer, GithubPullRequestState, GithubPullRequests, GithubScript, TestHub};

use super::github::{ada, add_with_token};
use super::{chat_world, sidebar};
use crate::gallery::pull_requests;

pub(in crate::gallery) fn chat_start() -> TestHub {
    let hub = test_hub::starts::with_reviewer();
    test_hub::starts::reviewing(&hub, &sidebar(&hub));
    hub
}

pub(in crate::gallery) fn workspace_start<T>(seed: impl FnOnce(&TestHub, &WorkspaceId) -> T) -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    seed(&hub, &focus);
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn start_queued() -> TestHub {
    let hub = chat_world(SessionStatus::WaitingApproval, chats::approval());
    test_hub::starts::waiting(&hub, &hub.last_session_id().unwrap());
    hub
}

pub(in crate::gallery) fn streaming() -> TestHub {
    streaming_on(TestHub::new())
}

pub(in crate::gallery) fn streaming_on(hub: TestHub) -> TestHub {
    let focus = sidebar(&hub);
    let chat = hub.chat(&focus, SessionStatus::Running, chats::streaming());
    hub.working_for(&chat, 72_400);
    hub.set_tail(&chat, chats::streaming_tail());
    hub
}

pub(in crate::gallery) fn steered() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    let chat = hub.chat(&focus, SessionStatus::Running, chats::steered());
    hub.working_for(&chat, 31_600);
    hub
}

pub(in crate::gallery) fn working_background() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    let chat = hub.chat(&focus, SessionStatus::Running, chats::started_in_background());
    hub.working_for(&chat, 48_300);
    hub.set_tail(&chat, chats::calling_tail());
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn waiting_on_checks() -> TestHub {
    let pull_requests = GithubPullRequests::default();
    pull_requests.set(182, GithubPullRequestState::Open);
    pull_requests.set_checks(182, 7, 0, 2);
    let hub = reading_github(pull_requests);
    let focus = sidebar(&hub);
    let chat = hub.chat(&focus, SessionStatus::Background, chats::waiting());
    let opened = sidebar_pr_state(7, 2);
    let mut wait = protocol::fixtures::pull_request_wait("w1");
    wait.session_id = chat.clone();
    wait.workspace_id = focus.clone();
    wait.call = Some("toolu-1".into());
    let followed = pull_requests_of_mut(&mut wait);
    followed.number = 182;
    let watch = followed.watch.as_mut().unwrap();
    watch.requested = PullRequestSelection::try_from(vec![PullRequestNumber::try_from(182).unwrap()]).unwrap();
    **watch = watch.recorded();
    hub.add_wait(&wait);
    hub.observe(observed::wait_read(chat, wait.id.clone(), read(vec![opened.pull_request.clone()])));
    hub.set_pull_request(&focus, Some(&opened));
    hub
}

/// Idle once the agent fixed the check the hub told it had failed, with the slower light, as #182's new checks run.
pub(in crate::gallery) fn following_pull_request() -> TestHub {
    let pull_requests = GithubPullRequests::default();
    pull_requests.set(182, GithubPullRequestState::Open);
    pull_requests.set_checks(182, 5, 0, 2);
    let hub = reading_github(pull_requests);
    let focus = sidebar(&hub);
    let chat = hub.chat(&focus, SessionStatus::Idle, follow_chats::following());
    on_github(&hub, &focus, false);
    let follow = follow_chats::follow(chat.clone(), focus.clone());
    hub.add_wait(&follow);
    hub.observe(observed::wait_read(chat, follow.id, follow_chats::read(5, 2)));
    hub.set_pull_request(&focus, Some(&sidebar_pr_state(5, 2)));
    hub
}

/// The follow ended once #182's required checks passed, and the agent queued it, which its chips show.
pub(in crate::gallery) fn followed_pull_request() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    hub.chat(&focus, SessionStatus::Idle, follow_chats::followed());
    on_github(&hub, &focus, true);
    hub
}

/// Links `focus`'s repository to GitHub, where #182 is open, or queued.
#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
fn on_github(hub: &TestHub, focus: &WorkspaceId, queued: bool) {
    let project = hub.workspaces().into_iter().find(|workspace| workspace.id == *focus).unwrap().project_id;
    hub.add_reference(follow_chats::on_github(&hub.link_to_github(&project), queued));
}

/// #182, open, with this many required checks passed and still running.
#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
fn sidebar_pr_state(passed: usize, running: usize) -> OwnPullRequest {
    let mut opened = pull_requests::checked(pull_requests::open(), passed, 0, running);
    opened.pull_request.number = PullRequestNumber::try_from(182).unwrap();
    opened.pull_request.summary.said.about.title = "Show PR state in the sidebar".to_string();
    opened
}

pub(in crate::gallery) fn several_follows() -> TestHub {
    let events =
        chats::answered("Keep an eye on the nine parser PRs.", "I’ll follow each PR until its required checks pass.");
    following(9, SessionStatus::Idle, events)
}

pub(in crate::gallery) fn calls_and_follows() -> TestHub {
    let mut events = first_turn(user_prompt("Follow the five parser PRs until their required checks pass."), []);
    for number in 1241..=1245 {
        let id = format!("follow-{number}");
        let input = serde_json::json!({ "pull_requests": [number], "until": "required_checks" });
        events.push(mcp(&id, &id, "roundhouse", "follow_pull_requests", input));
        events.push(mcp_said(&id, &format!("Following #{number} until its required checks pass."), false));
    }
    following(5, SessionStatus::Running, events)
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
fn following(count: u64, status: SessionStatus, events: Vec<EventBody>) -> TestHub {
    let prs = GithubPullRequests::default();
    for number in 1241..=1240 + count {
        prs.set(number, GithubPullRequestState::Open);
        prs.set_checks(number, 1, 0, 1);
    }
    let hub = reading_github(prs);
    let focus = sidebar(&hub);
    let chat = hub.chat(&focus, status, events);
    let project = hub.workspaces().into_iter().find(|w| w.id == focus).unwrap().project_id;
    let repo = hub.link_to_github(&project);
    for (follow, read, reference) in follow_chats::several(&chat, &focus, &repo, count, None) {
        hub.add_wait(&follow);
        hub.observe(observed::wait_read(chat.clone(), follow.id, read));
        hub.add_reference(reference);
    }
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn waiting_on_stacks() -> TestHub {
    let pull_requests = GithubPullRequests::default();
    pull_requests.set(6, GithubPullRequestState::Open);
    pull_requests.set(7, GithubPullRequestState::Open);
    pull_requests.stack(&[6, 7]);
    pull_requests.set(9, GithubPullRequestState::Queued);
    let hub = reading_github(pull_requests);
    let focus = sidebar(&hub);
    let chat = hub.chat(
        &focus,
        SessionStatus::Background,
        chats::answered(
            "Watch #7's stack for required checks and also wait for #9 to merge.",
            "I'm watching #6 and #7 for required checks, and #9 for its merge.",
        ),
    );
    let mut wait = protocol::fixtures::pull_request_wait("stack");
    wait.session_id = chat.clone();
    wait.workspace_id = focus.clone();
    let watch = pull_requests_of_mut(&mut wait).watch.as_mut().unwrap();
    **watch = watch.recorded();
    let mut seventh = protocol::fixtures::pull_request(7);
    seventh.stack.as_mut().unwrap().said.dependencies = vec![PullRequestNumber::try_from(6).unwrap()];
    let mut second = Follow { id: "merge".into(), call: Some("merge".into()), ..wait.clone() };
    second.started_at_ms = wait.started_at_ms + 1;
    let followed = pull_requests_of_mut(&mut second);
    (followed.until, followed.number) = (FollowUntil::Merged, 9);
    let watch = followed.watch.as_mut().unwrap();
    watch.requested =
        protocol::model::PullRequestSelection::try_from(vec![protocol::model::PullRequestNumber::try_from(9).unwrap()])
            .unwrap();
    let mut queued = protocol::fixtures::pull_request(9);
    queued.checks.as_mut().unwrap().said.checks[0].state = CheckState::Passed;
    queued.summary.said.queue = Some(QueueState::AwaitingChecks);
    hub.add_wait(&wait);
    hub.add_wait(&second);
    hub.observe(observed::wait_read(chat.clone(), "stack", read(vec![protocol::fixtures::pull_request(6), seventh])));
    hub.observe(observed::wait_read(chat, "merge", read(vec![queued])));
    hub
}

const TOKEN: &str = "gho_made_up_for_ada";

/// A hub reading GitHub as Ada, its default account, which serves `pull_requests`, so an open wait it reads again
/// finds what it was seeded with.
fn reading_github(pull_requests: GithubPullRequests) -> TestHub {
    let script = GithubScript {
        users: vec![(TOKEN, GithubAnswer::user(1, "ada", None))],
        pull_requests: Some(pull_requests),
        ..GithubScript::default()
    };
    let hub = TestHub::builder().github_script(script).build();
    add_with_token(&hub, ada(), Some(TOKEN));
    hub.github().set_default(&ada().account.id);
    hub
}

fn read(pull_requests: Vec<PullRequest>) -> WaitRead {
    WaitRead { pull_requests, observed_at_ms: 1, read_error: None, last_attempt_at_ms: 1, affected: Vec::new() }
}

pub(in crate::gallery) fn thinking_streaming() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    let chat = hub.chat(&focus, SessionStatus::Running, chats::thinking_so_far());
    hub.working_for(&chat, 12_700);
    hub.set_tail(&chat, chats::thinking_tail());
    hub
}

pub(in crate::gallery) fn steered_thinking() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    let chat = hub.chat(&focus, SessionStatus::Running, chats::steered_thinking());
    hub.working_for(&chat, 14_200);
    hub.set_tail(&chat, chats::thinking_tail());
    hub
}

fn three_queued() -> Vec<QueuedPrompt> {
    let claude = |name, effort| ModelSelection {
        agent: AgentKind::Claude,
        model: ModelName::named(name),
        effort,
        speed: Speed::Standard,
    };
    vec![
        QueuedPrompt {
            intent: None,
            client_msg_id: "queued-1".into(),
            prompt: Prompt::carrying(
                "Once that's in, add the PR state to the header as well, as in this sketch.",
                vec![Attachment {
                    id: "sketch".into(),
                    name: "header sketch.png".to_string(),
                    media_type: MediaType::Png,
                    size_bytes: 48_213,
                }],
            )
            .with_selection(claude("fable", Effort::High)),
            from: PromptFrom::Person,
            compaction: None,
        },
        QueuedPrompt {
            intent: None,
            client_msg_id: "queued-2".into(),
            prompt: Prompt::new("Then open a draft PR for all of it.").with_selection(claude("sonnet", Effort::Low)),
            from: PromptFrom::Person,
            compaction: None,
        },
        QueuedPrompt {
            intent: None,
            client_msg_id: "queued-3".into(),
            prompt: Prompt::new(
                "After that, look at whether the CLI should show it too. It lists workspaces with their \
                   branches, so the state could go beside each one, but only if it fits on one line at 80 columns."
                    .to_string(),
            )
            .with_selection(claude("opus", Effort::Xhigh)),
            from: PromptFrom::Person,
            compaction: None,
        },
    ]
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn queued() -> TestHub {
    let hub = streaming();
    let chat = hub.last_session_id().unwrap();
    let mut queued = three_queued();
    let files = &mut queued[0].prompt.files;
    let sketch = crate::gallery::pictures::badge(450, false);
    files[0].size_bytes = u64::try_from(sketch.len()).unwrap();
    hub.attachments().add_to_session(&chat, &files[0], sketch);
    files.push(Attachment {
        id: "source".into(),
        name: "Header.tsx".into(),
        media_type: MediaType::Text,
        size_bytes: 0,
    });
    hub.update_session(&chat, |session| session.queued = queued);
    hub
}

/// A `/compact` typed with what to keep, between two prompts.
#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn queued_compaction() -> TestHub {
    let hub = streaming();
    let mut queued = three_queued();
    queued.truncate(2);
    let keeping = "keep the failing test's output";
    queued.insert(
        1,
        QueuedPrompt {
            intent: None,
            client_msg_id: "queued-compaction".into(),
            prompt: Prompt::new(format!("/compact {keeping}")),
            from: PromptFrom::Person,
            compaction: Some(QueuedCompaction { keeping: Some(keeping.to_string()) }),
        },
    );
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| session.queued = queued);
    hub
}

/// The agent waits for the person to let it run the UI tests, while the news that #182's lint check failed waits in the
/// queue for the agent's turn to end.
#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn news_queued_during_an_approval() -> TestHub {
    let hub = chat_world(SessionStatus::WaitingApproval, chats::approval());
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| session.queued = vec![follow_chats::queued(1)]);
    // So the chip has where #182 stands on GitHub.
    let roundhouse = hub.projects().into_iter().find(|repo| repo.name == "roundhouse").unwrap();
    let repository = hub.link_to_github(&roundhouse.id);
    hub.add_reference(follow_chats::on_github(&repository, false));
    hub
}

/// Held after you stopped the chat, with a prompt another chat's agent sent first.
pub(in crate::gallery) fn queue_held() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    let directing = directing(&hub);
    let chat = hub.chat(&focus, SessionStatus::Idle, chats::stopped());
    let file =
        |name: &str, media_type| Attachment { id: name.into(), name: name.to_string(), media_type, size_bytes: 2_048 };
    hub.update_session(&chat, |session| {
        session.queued = three_queued();
        session.queued[0] = directed_chats::queued(&directing);
        session.queued[2].prompt.files =
            vec![file("workspaces.txt", MediaType::Text), file("header.png", MediaType::Png)];
        session.queue_held = true;
    });
    hub
}

/// A chat another chat's agent directs, with that chat in another workspace, at work.
pub(in crate::gallery) fn directed() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    let directing = directing(&hub);
    hub.chat(&focus, SessionStatus::Idle, directed_chats::directed(&directing));
    hub
}

/// The chat that directs another, at work in `birch`.
#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
fn directing(hub: &TestHub) -> SessionId {
    let birch = hub.find_workspace("birch").unwrap();
    hub.chat(&birch, SessionStatus::Running, directed_chats::directing())
}
