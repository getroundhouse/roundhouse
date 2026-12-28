use protocol::capability::calls::output::McpContent;
use protocol::capability::calls::{Call, CallOutput};
use protocol::client::reader::Reply;
use protocol::link::Link;

use super::remote_command;

pub struct ProposalReply {
    pub workspace: protocol::model::WorkspaceId,
    pub chat: protocol::model::SessionId,
    pub proposal: protocol::model::ProposalId,
    pub title: String,
    pub questions: usize,
    pub answers: usize,
    pub choice: Option<String>,
    pub with_note: bool,
}

/// Whether the hub recorded what the call did as a separate item, which has the row, so the call has none.
pub fn shown_by_another_item(call: &Call, reply: Option<&Reply>) -> bool {
    if remote_command::tool_of(call).is_some() {
        return remote_command::has_its_item(reply);
    }
    let Call::Mcp { server, tool, .. } = call else { return false };
    server.as_str() == protocol::worker::TOOLS_SERVER
        && protocol::worker::is_question_tool(tool)
        && reply
            .filter(|reply| !reply.is_error && reply.denied.is_none())
            .and_then(|reply| serde_json::from_str::<serde_json::Value>(answered(&reply.output)?).ok())
            .is_some_and(|record| record["question_id"].is_string())
}

/// What a tool of the hub's answered.
pub(super) fn answered(output: &CallOutput) -> Option<&str> {
    if let CallOutput::Words { text } = output {
        return Some(text);
    }
    let CallOutput::Mcp { content, .. } = output else { return None };
    content.iter().find_map(|block| if let McpContent::Text { text } = block { Some(text.as_str()) } else { None })
}

pub fn proposal_reply(call: &Call, answer: Option<&str>) -> Option<ProposalReply> {
    let Call::Mcp { server, tool, .. } = call else { return None };
    if server.as_str() != protocol::worker::TOOLS_SERVER || tool != "answer_chat_proposal" {
        return None;
    }
    let record: serde_json::Value = serde_json::from_str(answer?).ok()?;
    let Link::Workspace(workspace) = record["workspace"].as_str()?.parse().ok()? else { return None };
    let Link::Session(chat) = record["chat"].as_str()?.parse().ok()? else { return None };
    let Link::Proposal(proposal) = record["proposal"].as_str()?.parse().ok()? else { return None };
    let choice =
        record["letter"].as_str().zip(record["label"].as_str()).map(|(letter, label)| format!("{letter}, {label}"));
    Some(ProposalReply {
        workspace,
        chat,
        proposal,
        choice,
        title: record["title"].as_str()?.into(),
        questions: record["question_count"].as_u64()?.try_into().ok()?,
        answers: record["answer_count"].as_u64()?.try_into().ok()?,
        with_note: record["with_note"].as_bool()?,
    })
}
