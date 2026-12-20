//! Calls directed at an existing chat or workspace. Keep the subject live as its title and status change.

use protocol::capability::calls::Call;
use protocol::link::Link;

use super::Recorded;
use crate::follows::Subject;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Message,
    AnswerQuestion,
    Follow,
    Unfollow,
    RenameChat,
    ChangeChat,
    Stop,
    Close,
    Reopen,
    RenameWorkspace,
    Archive,
    Restore,
}

impl Action {
    pub fn title(self) -> &'static str {
        match self {
            Self::AnswerQuestion => "Answered",
            Self::Message => "Message",
            Self::Follow => "Following",
            Self::Unfollow => "Stopped following",
            Self::RenameChat | Self::RenameWorkspace => "Renamed",
            Self::ChangeChat => "Changed",
            Self::Stop => "Stopped",
            Self::Close => "Closed",
            Self::Reopen => "Reopened",
            Self::Archive => "Archived",
            Self::Restore => "Restored",
        }
    }
}

impl Recorded<'_> {
    /// Only describe a completed change once it succeeded. Stopping a follow also needs
    /// its answer to identify the chat, since the call names just the follow.
    pub fn directed(&self, answer: Option<&str>) -> Option<(Subject, Action)> {
        let Self::Typed(Call::Mcp { server, tool, input }) = *self else { return None };
        if server.as_str() != protocol::worker::TOOLS_SERVER {
            return None;
        }
        let chat = |record: &serde_json::Value, action| {
            let Link::Session(id) = record.get("chat")?.as_str()?.parse().ok()? else { return None };
            Some((Subject::Chat(id), action))
        };
        let workspace = |action| {
            let Link::Workspace(id) = input.get("workspace")?.as_str()?.parse().ok()? else { return None };
            Some((Subject::Workspace(id), action))
        };
        match tool.as_str() {
            "answer_chat_question" => chat(&serde_json::from_str(answer?).ok()?, Action::AnswerQuestion),
            "prompt_chat" => chat(input, Action::Message),
            "follow_chat" => chat(input, Action::Follow),
            "stop_following" => chat(&serde_json::from_str(answer?).ok()?, Action::Unfollow),
            _ if answer.is_none() => None,
            "change_chat" => {
                let settings = ["model", "effort", "mode"].iter().any(|field| input[*field].is_string());
                chat(input, if settings { Action::ChangeChat } else { Action::RenameChat })
            }
            "stop_chat" => chat(input, Action::Stop),
            "close_chat" => chat(input, Action::Close),
            "reopen_chat" => chat(input, Action::Reopen),
            "change_workspace" => workspace(Action::RenameWorkspace),
            "archive_workspace" => {
                // A deferred archive returns a sentence in text and an after_turn field in structured content.
                // Only a completed archive has the workspace receipt alone.
                let receipt: serde_json::Value = serde_json::from_str(answer?).ok()?;
                if receipt.get("after_turn").is_some() || receipt.get("workspace")? != input.get("workspace")? {
                    return None;
                }
                workspace(Action::Archive)
            }
            "restore_workspace" => workspace(Action::Restore),
            _ => None,
        }
    }
}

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

impl Recorded<'_> {
    pub fn changed_question(&self, answer: Option<&str>) -> bool {
        let Self::Typed(Call::Mcp { server, tool, .. }) = *self else { return false };
        server.as_str() == protocol::worker::TOOLS_SERVER
            && protocol::worker::is_question_tool(tool)
            && answer
                .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
                .is_some_and(|record| record["question_id"].is_string())
    }

    pub fn proposal_reply(&self, answer: Option<&str>) -> Option<ProposalReply> {
        let Self::Typed(Call::Mcp { server, tool, .. }) = *self else { return None };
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
}
