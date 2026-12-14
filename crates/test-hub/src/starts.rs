//! Messages and starts for the desktop and phone galleries and their navigation tests.

use protocol::event::EventBody;
use protocol::fixtures::events::{first_turn, mcp, mcp_said, replied, text, turn_ending_with, user_prompt};
use protocol::model::{
    AgentDescription, AgentKind, Follow, FollowNews, FollowOf, PromptDrop, QueuedPrompt, SessionId, SessionStatus,
    SetupStatus, StartedBy, Title, ToldBy, WorkspaceId,
};
use protocol::prompt::{Prompt, PromptFrom};
use serde_json::json;

use crate::TestHub;

const CALL: &str = "toolu-start";
const FOLLOW: &str = "parser";
const PROMPT: &str = "Fix the JSON parser so it accepts an empty array. Add a regression test.";

fn called(workspace: &WorkspaceId) -> Vec<EventBody> {
    let said = "I’ll work on the fixtures here.";
    let result =
        json!({"workspace": format!("roundhouse://workspace/{workspace}"), "follow": "roundhouse://follow/parser"});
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

fn by(caller: &SessionId) -> StartedBy {
    StartedBy::Session { session_id: caller.clone(), call: Some(CALL.into()) }
}

pub fn with_reviewer() -> TestHub {
    let codex = AgentDescription {
        kind: AgentKind::Codex,
        name: "Codex".into(),
        usage_heading: "Codex usage".into(),
        login: None,
        sign_in: None,
        capabilities: protocol::capability::Capabilities::default(),
    };
    TestHub::builder().agents(vec![crate::builder::default_claude(), codex]).build()
}

/// A second chat reviews the changes in the same worktree.
pub fn reviewing(hub: &TestHub, source: &WorkspaceId) -> (SessionId, SessionId) {
    let prompt = "Review the changes to the four parsers. Look for inputs that the old parsers accepted.";
    let receiver = hub.chat(source, SessionStatus::Running, vec![user_prompt(prompt)]);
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
    let caller = hub.chat(source, SessionStatus::Idle, events);
    hub.update_session(&receiver, |chat| {
        chat.started_by = by(&caller);
        chat.agent = AgentKind::Codex;
        chat.title = Title::tidied("Review the parsers");
    });
    (caller, receiver)
}

/// An agent sends a follow-up to an existing chat in another workspace.
pub fn messaging(hub: &TestHub, source: &WorkspaceId) -> (SessionId, SessionId) {
    let workspace = made(hub, source);
    let receiver = hub.chat(&workspace, SessionStatus::Running, vec![user_prompt(PROMPT)]);
    hub.update_session(&receiver, |chat| chat.title = Title::tidied("Fix the JSON parser"));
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
    (hub.chat(source, SessionStatus::Idle, events), receiver)
}

/// The workspace is ready to open while setup runs.
pub fn starting(hub: &TestHub, source: &WorkspaceId) -> (SessionId, WorkspaceId) {
    let workspace = made(hub, source);
    let caller = hub.chat(source, SessionStatus::Idle, called(&workspace));
    hub.update_workspace(&workspace, |record| {
        record.started_by = by(&caller);
        record.setup = SetupStatus::Running;
        record.title = Title::tidied("Accept empty arrays in the JSON parser");
    });
    hub.add_wait(&Follow {
        id: FOLLOW.into(),
        session_id: caller.clone(),
        workspace_id: source.clone(),
        call: Some(CALL.into()),
        told_by: ToldBy::Queue,
        of: FollowOf::Start { workspace: workspace.clone() },
        ended: None,
        started_at_ms: 1,
    });
    (caller, workspace)
}

fn received(hub: &TestHub, workspace: &WorkspaceId) -> (SessionId, QueuedPrompt) {
    let session = hub.chat(workspace, SessionStatus::Running, vec![user_prompt(PROMPT)]);
    hub.update_session(&session, |record| record.title = Title::tidied("Fix JSON parsing"));
    let setup = SetupStatus::Failed { code: Some(1) };
    hub.update_workspace(workspace, |record| record.setup = setup);
    let news = FollowNews::PromptTaken { workspace: workspace.clone(), session: session.clone(), setup };
    (session, queued(news))
}

fn queued(news: FollowNews) -> QueuedPrompt {
    QueuedPrompt {
        intent: None,
        client_msg_id: "follow:parser:1".into(),
        prompt: Prompt::new(json!(news).to_string()),
        from: PromptFrom::Follow { follow: FOLLOW.into(), news },
        compaction: None,
    }
}

fn told(hub: &TestHub, source: &WorkspaceId, workspace: &WorkspaceId, queued: QueuedPrompt, said: &str) -> SessionId {
    let mut events = called(workspace);
    let prompt =
        EventBody::UserPrompt { client_msg_id: Some(queued.client_msg_id), prompt: queued.prompt, from: queued.from };
    turn_ending_with(&mut events, prompt, [text("m4", said)], replied(said, 3, 0.01));
    hub.chat(source, SessionStatus::Idle, events)
}

/// The new agent got the prompt even though setup failed.
pub fn delivered(hub: &TestHub, source: &WorkspaceId) -> (SessionId, SessionId) {
    let workspace = made(hub, source);
    let (session, news) = received(hub, &workspace);
    let caller = told(hub, source, &workspace, news, "The parser agent has the prompt. I’ll check the setup log.");
    hub.update_workspace(&workspace, |record| record.started_by = by(&caller));
    (caller, session)
}

/// The person closed the new chat before its agent could take the prompt.
pub fn closed(hub: &TestHub, source: &WorkspaceId) -> (SessionId, SessionId) {
    let workspace = made(hub, source);
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    hub.close(&chat, 1);
    let news = FollowNews::PromptDropped {
        workspace: workspace.clone(),
        session: Some(chat.clone()),
        why: PromptDrop::ChatClosed,
    };
    let caller = told(hub, source, &workspace, queued(news), "I’ll leave the parser fix for now.");
    hub.update_workspace(&workspace, |record| record.started_by = by(&caller));
    (caller, chat)
}

pub fn not_made(hub: &TestHub, source: &WorkspaceId) -> SessionId {
    let workspace: WorkspaceId = "gone".into();
    let news = FollowNews::NotMade {
        workspace: workspace.clone(),
        name: "lisbon".into(),
        why: "The branch already exists.".into(),
    };
    told(hub, source, &workspace, queued(news), "I’ll check which workspace has that branch.")
}

/// The caller is still busy so the news sits in the queue.
#[expect(clippy::unwrap_used, reason = "the caller was just seeded on this test hub")]
pub fn waiting(hub: &TestHub, caller: &SessionId) -> SessionId {
    let workspace = made(hub, &hub.session(caller).unwrap().workspace_id);
    let (session, news) = received(hub, &workspace);
    hub.update_session(caller, |record| record.queued = vec![news]);
    session
}
