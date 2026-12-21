use protocol::capability::calls::Call;
use protocol::link::Link;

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

pub fn changed_question(call: &Call, answer: Option<&str>) -> bool {
    let Call::Mcp { server, tool, .. } = call else { return false };
    server.as_str() == protocol::worker::TOOLS_SERVER
        && protocol::worker::is_question_tool(tool)
        && answer
            .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
            .is_some_and(|record| record["question_id"].is_string())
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
