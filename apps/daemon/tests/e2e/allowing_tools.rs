#![cfg(test)]

use std::path::{Path, PathBuf};

use client_core::Connection;
use protocol::capability::approvals::Decision;
use protocol::client::chat_controls::{ChatControlState, ChatControlsClient, ChatStatus};
use protocol::client::reader::Document;
use protocol::client::switches::{SetOutcome, Switch};
use protocol::client::transcripts::TranscriptsClient;
use protocol::client::window::Window;
use protocol::event::{ChatEvent, ContentBlock, EventBody};
use protocol::fixtures::{allow_once, deny};
use protocol::model::{ApprovalId, ChatId, ToolUseId};

use crate::support::{TestDaemon, wait_until, workspace};

/// Claude's CLI asks about this even with full access, since it can't tell what it removes.
const UNCHECKED_REMOVAL: &str = "rm -rf \"$(cat scratch)\"";

fn to_remove(worktree: &Path, name: &str) -> PathBuf {
    let dir = worktree.join(name);
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(worktree.join("scratch"), name).unwrap();
    dir
}

/// How a request was answered and whether the hub's setting answered it, or `None` where nothing did, and whether the
/// answer came next.
type Answered = (Option<(Option<Decision>, bool)>, bool);

fn answered(events: &[ChatEvent]) -> Vec<Answered> {
    let answer = |at: usize, id| {
        events[at..].iter().enumerate().find_map(|(after, event)| match &event.body {
            EventBody::ApprovalResolved { approval_id, decision, by_setting } if approval_id == id => {
                Some(((decision.as_deref().cloned(), *by_setting), after == 1))
            }
            _ => None,
        })
    };
    let requests = events.iter().enumerate().filter_map(|(at, event)| match &event.body {
        EventBody::ApprovalRequested { approval_id, .. } => Some(answer(at, approval_id)),
        _ => None,
    });
    requests.map(|found| (found.clone().map(|(answer, _)| answer), found.is_some_and(|(_, next)| next))).collect()
}

/// When the person last did something, by the chat's record and by its workspace's, and when they last prompted it,
/// by its log.
fn last_active(client: &Connection, chat: &ChatControlState, events: &[ChatEvent]) -> [Option<i64>; 3] {
    let prompted = events.iter().rev().find(|event| matches!(event.body, EventBody::UserPrompt { .. }));
    [
        test_hub::listed_chats(client, &chat.workspace_id)
            .iter()
            .find(|row| row.id == chat.id)
            .map(|row| row.last_active_at_ms),
        workspace(client, &chat.workspace_id).user_active_at_ms,
        prompted.map(|event| event.ts_ms),
    ]
}

fn prompt_without_asking(client: &Connection, chat: &ChatId, prompt: &str) {
    let mut controls = client.snapshot(|api: ChatControlsClient| api.state(chat.clone()).watch()).unwrap();
    let document = Document { chat: chat.clone(), child: None };
    let mut transcript =
        client.snapshot(|api: TranscriptsClient| api.follow(document, Window::LATEST).watch()).unwrap();

    let sent = client.chat_prompt(chat, prompt, None).unwrap();
    let reply = waiting::thread::wait_ok(|| {
        let reply = test_hub::chat_meta(client, chat).reading.reply_seq;
        (reply > sent).then_some(reply).ok_or("waiting for the reply")
    });
    test_hub::block_on(waiting::task::for_signal("a reply without asking", async {
        loop {
            let rrpc::Update::Value(delta) = transcript.next().await.unwrap() else { continue };
            if let Some(waiting) = delta.waiting {
                assert!(waiting.requests.is_empty());
            }
            if delta.through >= reply {
                break;
            }
        }
        let last = controls.initial.activity.turn_started_at_ms;
        loop {
            let chat = match controls.next().await.unwrap() {
                rrpc::Update::Value(chat) | rrpc::Update::Replace(chat) => chat,
                rrpc::Update::Progress => continue,
            };
            assert_ne!(chat.activity.status, ChatStatus::WaitingApproval);
            if chat.activity.turn_started_at_ms != last && chat.activity.status == ChatStatus::Idle {
                break;
            }
        }
    }));
}

#[test]
fn a_hub_set_to_allow_it_allows_what_an_agent_with_full_access_asks_and_nobody_is_told_it_waits() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    let worktree = PathBuf::from(workspace.path.unwrap());
    assert_eq!(client.set_switch(Switch::AllowAskedInFullAccess, true).unwrap(), SetOutcome::Applied);
    let removed = to_remove(&worktree, "first");

    prompt_without_asking(&client, &chat.id, &format!("tool:{UNCHECKED_REMOVAL}"));

    assert!(!removed.exists(), "it ran without anyone answering");
    let events = daemon.wait_for_turn_end(&client, &chat.id, 1);
    let allowed = (Some((Some(allow_once()), true)), true);
    assert_eq!(
        answered(&events),
        std::slice::from_ref(&allowed),
        "the log says it was asked, and allowed by the setting"
    );
    let [active, its_workspace, prompted] = last_active(&client, &chat, &events);
    assert_eq!((active, its_workspace), (prompted, prompted), "the person did nothing since they prompted it");

    // A subagent's request counts as the agent's, so it's allowed the same.
    let removed = to_remove(&worktree, "second");
    prompt_without_asking(&client, &chat.id, &format!("agents-ask:2:{UNCHECKED_REMOVAL}"));

    assert!(!removed.exists());
    let events = daemon.wait_for_turn_end(&client, &chat.id, 2);
    assert_eq!(answered(&events)[1..], [allowed.clone(), allowed]);
}

/// The requests still open, in the order they were made, with the call each asks about.
fn open_requests(events: &[ChatEvent]) -> Vec<(ApprovalId, Option<ToolUseId>)> {
    let mut open = Vec::new();
    for event in events {
        match &event.body {
            EventBody::ApprovalRequested { approval_id, about, .. } => {
                open.push((approval_id.clone(), about.tool_use_id().cloned()));
            }
            EventBody::ApprovalResolved { approval_id, .. } => open.retain(|(id, _)| id != approval_id),
            _ => {}
        }
    }
    open
}

/// Whether each call that has a result was denied.
fn denied(events: &[ChatEvent]) -> Vec<(ToolUseId, bool)> {
    let blocks = events.iter().flat_map(|event| match &event.body {
        EventBody::AgentUser { blocks, .. } => blocks.as_slice(),
        _ => &[],
    });
    let result = |block: &ContentBlock| match block {
        ContentBlock::CallResult { tool_use_id, denied, .. } => Some((tool_use_id.clone(), denied.is_some())),
        _ => None,
    };
    blocks.filter_map(result).collect()
}

/// Both subagents ask to remove the same folder, so it's still there once one has been told it was denied, and gone
/// once the other is allowed. Which was which is in their calls' results.
#[test]
fn subagents_that_ask_at_once_each_get_the_answer_given_to_their_own_request() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    let removed = to_remove(&PathBuf::from(workspace.path.unwrap()), "gone");
    client.chat_prompt(&chat.id, &format!("agents-ask:2:{UNCHECKED_REMOVAL}"), None).unwrap();
    let mut open = Vec::new();
    wait_until("both subagents to ask", || {
        open = open_requests(&daemon.events(&chat.id));
        open.len() == 2
    });
    let [(first, first_call), (second, second_call)] = <[_; 2]>::try_from(open).unwrap();

    crate::support::answer_approval(&client, &chat.id, &first, deny(None)).unwrap();
    let any_denied = || denied(&daemon.events(&chat.id)).iter().any(|(_, denied)| *denied);
    wait_until("a subagent to be told it was denied", any_denied);
    let there_once_denied = removed.exists();
    crate::support::answer_approval(&client, &chat.id, &second, allow_once()).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 1);

    assert!(there_once_denied, "a subagent ran it once denied");
    assert!(!removed.exists(), "the allowed subagent didn't run it");
    let results = denied(&events);
    let of = |call: &Option<ToolUseId>| results.iter().find(|(id, _)| Some(id) == call.as_ref()).map(|(_, no)| *no);
    assert_eq!((of(&first_call), of(&second_call)), (Some(true), Some(false)), "whether each call was denied");
    let decided = events.iter().filter_map(|event| match &event.body {
        EventBody::ApprovalResolved { approval_id, decision, .. } => Some((approval_id, decision.as_deref().cloned())),
        _ => None,
    });
    assert_eq!(Vec::from_iter(decided), [(&first, Some(deny(None))), (&second, Some(allow_once()))]);
}
