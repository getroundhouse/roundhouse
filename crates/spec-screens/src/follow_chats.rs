//! A chat following #182 until its required checks pass, which the hub tells through the queue of what happens.

use protocol::event::EventBody;
use protocol::fixtures::events::{first_turn, replied, text, turn_ending_with, user_prompt};
use protocol::model::{
    Follow, FollowNews, FollowUntil, GithubRepositoryName, PullRequestNumber, PullRequestSelection, QueueState,
    QueuedPrompt, Reference, SessionId, ToldBy, WaitRead, WorkspaceId,
};
use protocol::prompt::{Prompt, PromptFrom};

pub const ID: &str = "f1";
pub const PULL_REQUEST: u64 = 182;
const TITLE: &str = "Show PR state in the sidebar";

fn number() -> PullRequestNumber {
    PullRequestNumber::try_from(PULL_REQUEST).unwrap()
}

/// Open, having told the chat of the check that failed.
pub fn follow(session: SessionId, workspace: WorkspaceId) -> Follow {
    let mut follow = Follow {
        session_id: session,
        workspace_id: workspace,
        call: None,
        told_by: ToldBy::Queue,
        ..protocol::fixtures::pull_request_wait(ID)
    };
    let followed = protocol::fixtures::pull_requests_of_mut(&mut follow);
    (followed.number, followed.until) = (PULL_REQUEST, FollowUntil::RequiredChecks);
    let watch = followed.watch.as_mut().unwrap();
    watch.requested = PullRequestSelection::from(number());
    **watch = watch.recorded();
    follow
}

/// What the hub last read of #182, as its new checks run: this many required ones passed, and still running.
pub fn read(passed: usize, running: usize) -> WaitRead {
    let mut opened = protocol::fixtures::checked(protocol::fixtures::pull_request(PULL_REQUEST), passed, 0, running);
    opened.summary.said.about.title = TITLE.to_string();
    WaitRead {
        pull_requests: vec![opened],
        observed_at_ms: 1,
        read_error: None,
        last_attempt_at_ms: 1,
        affected: Vec::new(),
    }
}

/// #182 as GitHub has it in `repository` now, open, or once `queued`, which its chips in the news show.
pub fn on_github(repository: &GithubRepositoryName, queued: bool) -> Reference {
    let mut pull_request = protocol::fixtures::pull_request(PULL_REQUEST);
    pull_request.repository = repository.clone();
    let said = &mut pull_request.summary.said;
    said.about.title = TITLE.to_string();
    said.about.url = format!("https://github.com/{repository}/pull/{PULL_REQUEST}");
    if queued {
        said.queue = Some(QueueState::AwaitingChecks);
    }
    Reference::PullRequest(pull_request)
}

/// The agent fixed the check that failed, and goes on following.
pub fn following() -> Vec<EventBody> {
    let opened = "I've opened #182, and I'm following it until its required checks pass.";
    let mut events = first_turn(
        user_prompt("Open a PR for this, and queue it once its required checks pass."),
        [text("msg-1", opened), replied(opened, 38, 0.11)],
    );
    let failed = FollowNews::ChecksFailed { pull_request: number(), checks: vec!["lint".into()] };
    let fixed = "The lint check failed on an unused import. I've removed it and pushed again.";
    turn_ending_with(
        &mut events,
        told(1, failed, "#182's checks failed: lint (roundhouse://follow/f1)."),
        [text("msg-2", fixed)],
        replied(fixed, 52, 0.14),
    );
    events
}

/// Its required checks passed, which ended it, and the agent queued it.
pub fn followed() -> Vec<EventBody> {
    let mut events = following();
    let passed = FollowNews::Reached { until: FollowUntil::RequiredChecks, pull_requests: vec![number()] };
    let queued = "#182's required checks passed, so I've added it to the merge queue.";
    turn_ending_with(
        &mut events,
        told(2, passed, "The required checks passed on #182, which ended roundhouse://follow/f1."),
        [text("msg-3", queued)],
        replied(queued, 9, 0.03),
    );
    events
}

/// The `count`th it tells, that #182's lint check failed, waiting in the chat's queue.
pub fn queued(count: u32) -> QueuedPrompt {
    let failed = FollowNews::ChecksFailed { pull_request: number(), checks: vec!["lint".into()] };
    QueuedPrompt {
        intent: None,
        client_msg_id: format!("follow:{ID}:{count}").into(),
        prompt: Prompt::new(format!("#{PULL_REQUEST}'s checks failed: lint (roundhouse://follow/{ID}).")),
        from: PromptFrom::Follow { follow: ID.into(), news: failed },
        compaction: None,
    }
}

/// The `count`th the follow told, as the hub tells it.
fn told(count: u32, news: FollowNews, said: &str) -> EventBody {
    EventBody::UserPrompt {
        client_msg_id: Some(format!("follow:{ID}:{count}").into()),
        prompt: Prompt::new(said),
        from: PromptFrom::Follow { follow: ID.into(), news },
    }
}

/// Each PR has its own follow. Give one a failed check to show it first even on a narrow screen.
pub fn several(
    chat: &SessionId,
    workspace: &WorkspaceId,
    repository: &GithubRepositoryName,
    count: u64,
    failed: Option<u64>,
) -> Vec<(Follow, WaitRead, Reference)> {
    (1..=count)
        .map(|at| {
            let number = 1240 + at;
            let mut item = follow(chat.clone(), workspace.clone());
            item.id = format!("follow-{number}").into();
            item.started_at_ms = i64::try_from(at).unwrap();
            let of = protocol::fixtures::pull_requests_of_mut(&mut item);
            of.number = number;
            let watch = of.watch.as_mut().unwrap();
            watch.requested = PullRequestSelection::from(PullRequestNumber::try_from(number).unwrap());
            let mut pr = protocol::fixtures::pull_request(number);
            pr.repository = repository.clone();
            pr.summary.said.about.url = format!("https://github.com/{repository}/pull/{number}");
            if failed == Some(number) {
                pr = protocol::fixtures::checked(pr, 1, 1, 0);
                pr.checks.as_mut().unwrap().said.checks[1].name = "lint".into();
            } else {
                pr = protocol::fixtures::checked(pr, 1, 0, 1);
            }
            let reading = WaitRead { pull_requests: vec![pr.clone()], ..read(0, 1) };
            (item, reading, Reference::PullRequest(pr))
        })
        .collect()
}
