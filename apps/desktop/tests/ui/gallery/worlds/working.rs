use protocol::attachment::{Attachment, MediaType};
use protocol::fixtures::observed;
use protocol::model::{
    CheckState, PullRequest, PullRequestNumber, PullRequestSelection, QueueState, QueuedCompaction, QueuedPrompt,
    SessionStatus, Wait, WaitRead, WaitUntil,
};
use protocol::prompt::{Prompt, PromptFrom};
use spec_screens::chats;
use test_hub::World;

use super::{chat_world, sidebar};
use crate::gallery::pull_requests;

pub(in crate::gallery) fn streaming() -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    let chat = world.chat(&focus, SessionStatus::Running, chats::streaming());
    world.tails.insert(chat.clone(), chats::streaming_tail());
    world.working_for(&chat, 72_400);
    world
}

pub(in crate::gallery) fn steered() -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    let chat = world.chat(&focus, SessionStatus::Running, chats::steered());
    world.working_for(&chat, 31_600);
    world
}

pub(in crate::gallery) fn working_background() -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    let chat = world.chat(&focus, SessionStatus::Running, chats::started_in_background());
    world.tails.insert(chat.clone(), chats::calling_tail());
    world.working_for(&chat, 48_300);
    world
}

pub(in crate::gallery) fn waiting_on_checks() -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    let chat = world.chat(&focus, SessionStatus::Background, chats::waiting());
    let mut opened = pull_requests::checked(pull_requests::open(), 7, 0, 2);
    opened.pull_request.number = PullRequestNumber::try_from(182).unwrap();
    opened.pull_request.summary.said.about.title = "Show PR state in the sidebar".to_string();
    let mut wait = protocol::fixtures::pull_request_wait("w1");
    wait.session_id = chat.clone();
    wait.workspace_id = focus.clone();
    wait.call = Some("toolu-1".into());
    wait.number = 182;
    let watch = wait.watch.as_mut().unwrap();
    watch.requested = PullRequestSelection::try_from(vec![PullRequestNumber::try_from(182).unwrap()]).unwrap();
    **watch = watch.recorded();
    world.observe(observed::wait_read(chat.clone(), wait.id.clone(), read(vec![opened.pull_request.clone()])));
    world.sessions.iter_mut().filter(|session| session.id == chat).for_each(|session| {
        session.waits = vec![wait.clone()];
    });
    world.github_says.pull_requests.insert(focus, opened);
    world
}

pub(in crate::gallery) fn waiting_on_stacks() -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    let chat = world.chat(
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
    let watch = wait.watch.as_mut().unwrap();
    **watch = watch.recorded();
    let mut seventh = protocol::fixtures::pull_request(7);
    seventh.stack.as_mut().unwrap().said.dependencies = vec![PullRequestNumber::try_from(6).unwrap()];
    world.observe(observed::wait_read(chat.clone(), "stack", read(vec![protocol::fixtures::pull_request(6), seventh])));
    let mut second = Wait { id: "merge".into(), until: WaitUntil::Merged, ..wait.clone() };
    second.number = 9;
    second.started_at_ms = wait.started_at_ms + 1;
    let watch = second.watch.as_mut().unwrap();
    watch.requested =
        protocol::model::PullRequestSelection::try_from(vec![protocol::model::PullRequestNumber::try_from(9).unwrap()])
            .unwrap();
    let mut queued = protocol::fixtures::pull_request(9);
    queued.checks.as_mut().unwrap().said.checks[0].state = CheckState::Passed;
    queued.summary.said.queue = Some(QueueState::AwaitingChecks);
    world.observe(observed::wait_read(chat.clone(), "merge", read(vec![queued])));
    world.sessions.iter_mut().filter(|session| session.id == chat).for_each(|session| {
        session.waits = vec![wait.clone(), second.clone()];
    });
    world
}

fn read(pull_requests: Vec<PullRequest>) -> WaitRead {
    WaitRead { pull_requests, observed_at_ms: 1, read_error: None, last_attempt_at_ms: 1, affected: Vec::new() }
}

pub(in crate::gallery) fn thinking_streaming() -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    let chat = world.chat(&focus, SessionStatus::Running, chats::thinking_so_far());
    world.tails.insert(chat.clone(), chats::thinking_tail());
    world.working_for(&chat, 12_700);
    world
}

pub(in crate::gallery) fn steered_thinking() -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    let chat = world.chat(&focus, SessionStatus::Running, chats::steered_thinking());
    world.tails.insert(chat.clone(), chats::thinking_tail());
    world.working_for(&chat, 14_200);
    world
}

fn three_queued() -> Vec<QueuedPrompt> {
    vec![
        QueuedPrompt {
            client_msg_id: "queued-1".into(),
            prompt: Prompt::carrying(
                "Once that's in, add the PR state to the header as well, as in this sketch.",
                vec![Attachment {
                    id: "sketch".into(),
                    name: "header sketch.png".to_string(),
                    media_type: MediaType::Png,
                    size_bytes: 48_213,
                }],
            ),
            from: PromptFrom::Person,
            compaction: None,
        },
        QueuedPrompt {
            client_msg_id: "queued-2".into(),
            prompt: Prompt::new("Then open a draft PR for all of it."),
            from: PromptFrom::Person,
            compaction: None,
        },
        QueuedPrompt {
            client_msg_id: "queued-3".into(),
            prompt: Prompt::new(
                "After that, look at whether the CLI should show it too. It lists workspaces with their \
                   branches, so the state could go beside each one, but only if it fits on one line at 80 columns."
                    .to_string(),
            ),
            from: PromptFrom::Person,
            compaction: None,
        },
    ]
}

pub(in crate::gallery) fn queued() -> World {
    let mut world = streaming();
    world.sessions.last_mut().unwrap().queued = three_queued();
    world
}

/// A `/compact` typed with what to keep, between two prompts.
pub(in crate::gallery) fn queued_compaction() -> World {
    let mut world = streaming();
    let mut queued = three_queued();
    queued.truncate(2);
    let keeping = "keep the failing test's output";
    queued.insert(
        1,
        QueuedPrompt {
            client_msg_id: "queued-compaction".into(),
            prompt: Prompt::new(format!("/compact {keeping}")),
            from: PromptFrom::Person,
            compaction: Some(QueuedCompaction { keeping: Some(keeping.to_string()) }),
        },
    );
    world.sessions.last_mut().unwrap().queued = queued;
    world
}

pub(in crate::gallery) fn queue_held() -> World {
    let mut world = chat_world(SessionStatus::Idle, chats::stopped());
    let chat = world.sessions.last_mut().unwrap();
    chat.queued = three_queued();
    let file =
        |name: &str, media_type| Attachment { id: name.into(), name: name.to_string(), media_type, size_bytes: 2_048 };
    chat.queued[2].prompt.files = vec![file("workspaces.txt", MediaType::Text), file("header.png", MediaType::Png)];
    chat.queue_held = true;
    world
}
