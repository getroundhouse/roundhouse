//! The two sides of an answer across workspaces.

use protocol::event::EventBody;
use protocol::fixtures::events::{first_turn, mcp, mcp_said, replied, text, turn_ending_with, user_prompt};
use protocol::link::Link;
use protocol::model::{
    OptionPlace, ProposalPart, ProposalResponse, Response, RevisionNumber, SessionId, SessionStatus, WorkspaceId,
};
use protocol::prompt::{Prompt, PromptFrom};
use serde_json::json;

use crate::TestHub;

const ID: &str = "where-to-index";
const NOTE: &str = "Keep one index for all devices.";
const START: &str = "Plan the search";
const ASK: &str = "Decide where to build the index.";

fn other_workspace(hub: &TestHub, focus: &WorkspaceId) -> WorkspaceId {
    hub.workspace(&hub.workspace_record(focus).project_id, "lisbon")
}

fn add_reply(hub: &TestHub, workspace: &WorkspaceId, chat: &SessionId, by: &SessionId) {
    let mut proposal = protocol::fixtures::proposal(ID);
    proposal.workspace_id = workspace.clone();
    proposal.session_id = chat.clone();
    proposal.current.call = Some("where".into());
    proposal.current.response = Some(Response::Replied(ProposalResponse {
        by: Some(by.clone()),
        answers: vec![ProposalPart::Chosen { place: OptionPlace(0) }],
        note: NOTE.into(),
        at_ms: 0,
    }));
    proposal.revisions = vec![proposal.current.summary()];
    hub.add_proposal(&proposal);
}

fn asked() -> Vec<EventBody> {
    let said = "The index could live on the hub or on each device.";
    first_turn(
        user_prompt(ASK),
        [
            text("first", said),
            mcp("ask", "where", "roundhouse", "propose", json!({"title":"Search"})),
            mcp_said("where", "Proposed Search.", false),
            replied(said, 8, 0.02),
        ],
    )
}

pub fn answering(hub: &TestHub, focus: &WorkspaceId) -> (SessionId, SessionId) {
    let workspace = other_workspace(hub, focus);
    let target = hub.chat(&workspace, SessionStatus::Idle, asked());
    let proposal = Link::Proposal(ID.into()).to_string();
    let input = json!({"proposal":proposal,"revision":1,"answers":[{"question":1,"letter":"A"}],"note":NOTE});
    let result = json!({
        "proposal":proposal, "revision":1,"title":"Search","chat":Link::Session(target.clone()).to_string(),
        "workspace":Link::Workspace(workspace.clone()).to_string(),"question_count":1,"answer_count":1,
        "letter":"A","label":"On the hub","with_note":true
    });
    let said = "I asked the other chat to keep the index on the hub.";
    let events = first_turn(
        user_prompt("Answer the search proposal. We need one index for all devices."),
        [
            mcp("choose", "reply", "roundhouse", "answer_chat_proposal", input),
            mcp_said("reply", &result.to_string(), false),
            text("second", said),
            replied(said, 10, 0.05),
        ],
    );
    let source = hub.chat(focus, SessionStatus::Idle, events);
    add_reply(hub, &workspace, &target, &source);
    (source, target)
}

pub fn answered(hub: &TestHub, focus: &WorkspaceId) -> (SessionId, SessionId) {
    reply_to_search(hub, focus, false)
}

pub fn queued_reply(hub: &TestHub, focus: &WorkspaceId) {
    reply_to_search(hub, focus, true);
}

fn reply_to_search(hub: &TestHub, focus: &WorkspaceId, held: bool) -> (SessionId, SessionId) {
    let source = hub.chat(&other_workspace(hub, focus), SessionStatus::Idle, vec![user_prompt(START)]);
    let mut events = asked();
    let from =
        PromptFrom::ProposalResponse { proposal: ID.into(), revision: RevisionNumber::FIRST, by: Some(source.clone()) };
    let prompt = Prompt::new("Another chat answered Search.");
    let target = if held {
        let target = hub.chat(focus, SessionStatus::Idle, events);
        hub.update_session(&target, |chat| {
            chat.queue_held = true;
            chat.queued.push(protocol::model::QueuedPrompt {
                client_msg_id: "search-reply".into(),
                prompt,
                from,
                intent: None,
                compaction: None,
            });
        });
        target
    } else {
        let told = EventBody::UserPrompt { client_msg_id: None, from, prompt };
        let said = "I’ll build the index on the hub so every device can use it.";
        turn_ending_with(&mut events, told, [text("second", said)], replied(said, 9, 0.03));
        hub.chat(focus, SessionStatus::Idle, events)
    };
    add_reply(hub, focus, &target, &source);
    (target, source)
}
