//! Messages and starts for the desktop and phone galleries and their navigation tests.

use protocol::event::EventBody;
use protocol::fixtures::events::{first_turn, mcp, mcp_said, replied, text, turn_ending_with, user_prompt};
use protocol::model::{
    AgentDescription, AgentKind, ChatId, Follow, FollowNews, FollowOf, ModelService, PromptDrop, SetupStatus,
    StartedBy, Title, ToldBy, WorkspaceId,
};
use protocol::prompt::{Prompt, PromptFrom};
use serde_json::json;

use crate::{AgentOffer, TestHub, Turn};

const CALL: &str = "toolu-start";
const FOLLOW: &str = "parser";
const PROMPT: &str = "Fix the JSON parser so it accepts an empty array. Add a regression test.";

fn called(workspace: &WorkspaceId) -> Vec<EventBody> {
    let said = "I’ll work on the fixtures here.";
    let result = json!({"workspace": format!("roundhouse://workspace/{workspace}"), "follow_id":"parser"});
    first_turn(
        user_prompt("Start a workspace for the JSON parser fix and update the fixtures here."),
        [
            text("m1", "I’ll give the parser fix its own workspace."),
            mcp("m2", CALL, "roundhouse", "start_workspace", json!({ "prompt": PROMPT })),
            mcp_said(CALL, &result.to_string(), false),
            text("m3", said),
            replied(said, 9, 0.03),
        ],
    )
}

fn made(hub: &TestHub, source: &WorkspaceId) -> WorkspaceId {
    hub.workspace(&hub.workspace_record(source).project_id, "lisbon")
}

fn by(caller: &ChatId) -> StartedBy {
    StartedBy::Chat { chat_id: caller.clone(), call: Some(CALL.into()) }
}

pub fn with_reviewer() -> TestHub {
    let codex = AgentDescription {
        kind: AgentKind::Codex,
        name: "Codex".into(),
        managed_version: None,
        usage_heading: "Codex usage".into(),
        login: None,
        sign_in: None,
        capabilities: protocol::capability::Capabilities::default(),
    };
    let reviewer = AgentOffer::discoverable(codex, Some(ModelService::OpenAi));
    TestHub::builder().agent_offers(vec![crate::builder::default_claude(), reviewer]).build()
}

/// A second chat reviews the changes in the same worktree.
pub fn reviewing(hub: &TestHub, source: &WorkspaceId) -> (ChatId, ChatId) {
    let prompt = "Review the changes to the four parsers. Look for inputs that the old parsers accepted.";
    let receiver = hub.chat(source, Turn::Working, vec![user_prompt(prompt)]);
    let result = json!({"chat":format!("roundhouse://chat/{receiver}"), "following":false});
    let said = "Codex is reviewing the changes in a new chat.";
    let events = first_turn(
        user_prompt("Have Codex review the parser changes here."),
        [
            mcp("m1", CALL, "roundhouse", "start_chat", json!({"agent":"codex","prompt":prompt})),
            mcp_said(CALL, &result.to_string(), false),
            text("m2", said),
            replied(said, 4, 0.01),
        ],
    );
    let caller = hub.chat(source, Turn::Idle, events);
    hub.set_started_by(&receiver, by(&caller));
    hub.set_agent(&receiver, |agent| agent.selection.agent = AgentKind::Codex);
    hub.set_title(&receiver, Title::tidied("Review the parsers"));
    (caller, receiver)
}

/// An agent sends a follow-up to an existing chat in another workspace.
pub fn messaging(hub: &TestHub, source: &WorkspaceId) -> (ChatId, ChatId) {
    let workspace = made(hub, source);
    let receiver = hub.chat(&workspace, Turn::Working, vec![user_prompt(PROMPT)]);
    hub.set_title(&receiver, Title::tidied("Fix the JSON parser"));
    let chat = format!("roundhouse://chat/{receiver}");
    let result = json!({"chat":chat, "delivery":"sent", "status":"working"});
    let prompt = "Keep the old error message for trailing commas.";
    let said = "I’ve asked the parser agent to keep the error message.";
    let events = first_turn(
        user_prompt("Remind the parser agent that the error for a trailing comma needs to stay the same."),
        [
            mcp("m1", CALL, "roundhouse", "prompt_chat", json!({"chat":chat,"text":prompt})),
            mcp_said(CALL, &result.to_string(), false),
            text("m2", said),
            replied(said, 4, 0.01),
        ],
    );
    (hub.chat(source, Turn::Idle, events), receiver)
}

/// A follow continues after the first report, even as the other agent's commands run on.
pub fn following_chat(hub: &TestHub, source: &WorkspaceId) -> (ChatId, ChatId) {
    let workspace = made(hub, source);
    let receiver = hub.chat(&workspace, Turn::Working, vec![user_prompt(PROMPT)]);
    hub.set_title(&receiver, Title::tidied("Fix the JSON parser"));
    let chat = format!("roundhouse://chat/{receiver}");
    let result = json!({"chat":chat,"follow_id":FOLLOW,"follow_ended":false});
    let said = "I’ll keep an eye on the parser change.";
    let mut events = first_turn(
        user_prompt("Follow the chat fixing the JSON parser."),
        [
            mcp("m1", CALL, "roundhouse", "follow_chat", json!({"chat":chat})),
            mcp_said(CALL, &result.to_string(), false),
            text("m2", said),
            replied(said, 4, 0.01),
        ],
    );
    let event = protocol::model::ChatNews::TurnEnded {
        get_transcript_before: Some(protocol::model::Seq::FIRST.next()),
        background: vec![protocol::event::TaskKind::Command; 2],
    };
    let prompt = prompt_with(FollowNews::Chat { chat: receiver.clone(), event: Box::new(event) });
    let said = "The parser fix is in. The tests are still running.";
    turn_ending_with(&mut events, prompt, [text("m3", said)], replied(said, 3, 0.01));
    let caller = hub.chat(source, Turn::Idle, events);
    hub.add_wait(&Follow {
        id: FOLLOW.into(),
        chat_id: caller.clone(),
        workspace_id: source.clone(),
        call: None,
        told_by: ToldBy::Prompt,
        of: FollowOf::Chat { chat: receiver.clone() },
        ended: None,
        started_at_ms: 1,
    });
    (caller, receiver)
}

/// A third chat hears about one chat stopping another. Both names can change independently.
pub fn stopped_turn(hub: &TestHub, source: &WorkspaceId) -> (ChatId, ChatId) {
    use protocol::model::{ChatNews, Seq, StoppedBy};
    let workspace = made(hub, source);
    let by = hub.chat(&workspace, Turn::Idle, vec![user_prompt("Review the parser changes")]);
    let receiver = hub.chat(&workspace, Turn::Idle, vec![user_prompt("Fix the JSON parser")]);
    let event = ChatNews::TurnStopped {
        get_transcript_before: Seq::FIRST.next(),
        stopped_by: StoppedBy::Chat { chat: by.clone() },
    };
    let prompt = prompt_with(FollowNews::Chat { chat: receiver, event: Box::new(event) });
    let said = "The parser fix is paused. I’ll wait for the review.";
    let events = first_turn(prompt, [text("m1", said), replied(said, 3, 0.01)]);
    (hub.chat(source, Turn::Idle, events), by)
}

/// The call to stop carries only a follow ID. The answer names the chat.
pub fn stopped_following_chat(hub: &TestHub, source: &WorkspaceId) -> (ChatId, ChatId) {
    let workspace = made(hub, source);
    let question = "Should an empty object return the same error as an empty array?";
    let receiver = hub.chat(
        &workspace,
        Turn::Working,
        vec![
            user_prompt(PROMPT),
            protocol::fixtures::approval_request(
                "q",
                protocol::fixtures::asking(vec![protocol::fixtures::question(question, &["Yes", "No"], false)]),
            )
            .into(),
        ],
    );
    hub.set_title(&receiver, Title::tidied("Fix the JSON parser"));
    let event = protocol::model::ChatNews::Asked {
        question_id: "q".into(),
        question_count: 1,
        first_question: question.into(),
        omitted_chars: None,
    };
    let prompt = prompt_with(FollowNews::Chat { chat: receiver.clone(), event: Box::new(event) });
    let result = json!({"chat":format!("roundhouse://chat/{receiver}"),"follow_id":FOLLOW,"follow_ended":true,"end_reason":"cancelled"});
    let said = "The parser needs your input. I’ve stopped following it.";
    let events = first_turn(
        prompt,
        [
            mcp("m1", CALL, "roundhouse", "stop_following", json!({"follow_id":FOLLOW})),
            mcp_said(CALL, &result.to_string(), false),
            text("m2", said),
            replied(said, 3, 0.01),
        ],
    );
    (hub.chat(source, Turn::Idle, events), receiver)
}

/// The workspace is ready to open while setup runs.
pub fn starting(hub: &TestHub, source: &WorkspaceId) -> (ChatId, WorkspaceId) {
    let workspace = made(hub, source);
    let caller = hub.chat(source, Turn::Idle, called(&workspace));
    hub.update_workspace(&workspace, |record| {
        record.started_by = by(&caller);
        record.title = Title::tidied("Accept empty arrays in the JSON parser");
    });
    start_setup(hub, &workspace);
    hub.add_wait(&Follow {
        id: FOLLOW.into(),
        chat_id: caller.clone(),
        workspace_id: source.clone(),
        call: Some(CALL.into()),
        told_by: ToldBy::Prompt,
        of: FollowOf::Start { workspace: workspace.clone() },
        ended: None,
        started_at_ms: 1,
    });
    (caller, workspace)
}

#[expect(clippy::expect_used, reason = "the fixture has a ready workspace")]
fn start_setup(hub: &TestHub, workspace: &WorkspaceId) {
    crate::block_on(hub.hub().seed_setup(workspace)).expect("setup to start");
}

#[expect(clippy::expect_used, reason = "the fixture has a running setup")]
pub fn setup_succeeded(hub: &TestHub, workspace: &WorkspaceId) {
    crate::block_on(hub.hub().seed_setup_exit(workspace, 0)).expect("setup to finish");
}

fn received(hub: &TestHub, workspace: &WorkspaceId) -> (ChatId, FollowNews) {
    let chat = hub.chat(workspace, Turn::Working, vec![user_prompt(PROMPT)]);
    hub.set_title(&chat, Title::tidied("Fix JSON parsing"));
    let setup = SetupStatus::Failed { code: Some(1) };
    hub.update_workspace(workspace, |record| record.setup = setup);
    let news =
        FollowNews::PromptTaken { chat_follow_id: None, workspace: workspace.clone(), chat: chat.clone(), setup };
    (chat, news)
}

fn prompt_with(news: FollowNews) -> EventBody {
    EventBody::UserPrompt {
        client_msg_id: Some("follow:parser:1".into()),
        prompt: Prompt::new(json!(news).to_string()),
        from: PromptFrom::Follow { follow: FOLLOW.into(), news },
    }
}

fn told(hub: &TestHub, source: &WorkspaceId, workspace: &WorkspaceId, news: FollowNews, said: &str) -> ChatId {
    let mut events = called(workspace);
    turn_ending_with(&mut events, prompt_with(news), [text("m4", said)], replied(said, 3, 0.01));
    hub.chat(source, Turn::Idle, events)
}

/// The new agent got the prompt even though setup failed.
pub fn delivered(hub: &TestHub, source: &WorkspaceId) -> (ChatId, ChatId) {
    let workspace = made(hub, source);
    let (chat, news) = received(hub, &workspace);
    let caller = told(hub, source, &workspace, news, "The parser agent has the prompt. I’ll check the setup log.");
    hub.update_workspace(&workspace, |record| record.started_by = by(&caller));
    (caller, chat)
}

/// The person closed the new chat before its agent could take the prompt.
pub fn closed(hub: &TestHub, source: &WorkspaceId) -> (ChatId, ChatId) {
    let workspace = made(hub, source);
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    hub.close(&chat, 1);
    let news = FollowNews::PromptDropped {
        chat_follow_id: None,
        workspace: workspace.clone(),
        chat: Some(chat.clone()),
        why: PromptDrop::ChatClosed,
    };
    let caller = told(hub, source, &workspace, news, "I’ll leave the parser fix for now.");
    hub.update_workspace(&workspace, |record| record.started_by = by(&caller));
    (caller, chat)
}

pub fn not_made(hub: &TestHub, source: &WorkspaceId) -> ChatId {
    let workspace: WorkspaceId = "gone".into();
    let news = FollowNews::NotMade {
        workspace: workspace.clone(),
        name: "lisbon".into(),
        why: "The branch already exists.".into(),
    };
    told(hub, source, &workspace, news, "I’ll check which workspace has that branch.")
}

fn changes(hub: &TestHub, source: &WorkspaceId, prompt: &str, calls: &[(&str, serde_json::Value)]) -> ChatId {
    let mut events = Vec::new();
    for (index, (name, input)) in calls.iter().enumerate() {
        let id = format!("call-{index}");
        let key = if input.get("chat").is_some() { "chat" } else { "workspace" };
        events.push(mcp(&format!("m{index}"), &id, "roundhouse", name, input.clone()));
        events.push(mcp_said(&id, &json!({(key):input[key]}).to_string(), false));
    }
    let said = "Done.";
    events.extend([text("last", said), replied(said, 3, 0.01)]);
    hub.chat(source, Turn::Idle, first_turn(user_prompt(prompt), events))
}

pub fn changing_chats(hub: &TestHub, source: &WorkspaceId) -> (ChatId, ChatId) {
    let workspace = made(hub, source);
    let receiver = hub.chat(&workspace, Turn::Idle, vec![user_prompt(PROMPT)]);
    hub.set_title(&receiver, Title::tidied("Review the parsers"));
    let chat = format!("roundhouse://chat/{receiver}");
    let caller = changes(
        hub,
        source,
        "Stop the review and put it in plan mode. Rename it, then close and reopen it.",
        &[
            ("stop_chat", json!({"chat":chat})),
            ("change_chat", json!({"chat":chat, "model":"gpt-5.5", "effort":"high", "mode":"plan"})),
            ("change_chat", json!({"chat":chat, "title":"Review the parsers"})),
            ("close_chat", json!({"chat":chat})),
            ("reopen_chat", json!({"chat":chat})),
        ],
    );
    (caller, receiver)
}

pub fn changing_workspaces(hub: &TestHub, source: &WorkspaceId) -> (ChatId, WorkspaceId) {
    let workspace = made(hub, source);
    hub.update_workspace(&workspace, |record| record.title = Title::tidied("Parser errors"));
    start_setup(hub, &workspace);
    let old = hub.workspace(&hub.workspace_record(source).project_id, "oslo");
    hub.update_workspace(&old, |record| {
        record.title = Title::tidied("Move the JSON parser");
        record.status = protocol::model::WorkspaceStatus::Archived;
    });
    let link = format!("roundhouse://workspace/{workspace}");
    let caller = changes(
        hub,
        source,
        "Archive the JSON parser work. Restore the error fix and call it Parser errors.",
        &[
            ("archive_workspace", json!({"workspace":format!("roundhouse://workspace/{old}")})),
            ("restore_workspace", json!({"workspace":link})),
            ("change_workspace", json!({"workspace":link, "title":"Parser errors"})),
        ],
    );
    (caller, workspace)
}
