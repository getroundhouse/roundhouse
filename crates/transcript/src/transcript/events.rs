use client_core::FileToSend;
use gpui_kit::FocusHandle;
use protocol::model::{ProposalId, SubagentId, WorkspaceId};
use protocol::prompt::Prompt;

#[derive(Clone, Debug)]
pub enum TranscriptEvent {
    /// Something failed that the user should hear about.
    Error(String),
    /// What was typed and attached is handed back, to be offered again.
    NotSent { message: String, prompt: Prompt<FileToSend> },
    /// So anything derived from the worktree may be out of date.
    TurnEnded,
    /// `left` is the focus of the one that went, if one did, so focus that was in it can move to what's drawn now.
    Asking { left: Option<FocusHandle> },
    /// So the hub can keep it: within a moment while it's typed, or at once as something's chosen or it's answered.
    Answering { at_once: bool },
    /// `title` is what its call says it's for, for a subagent whose record hasn't come.
    OpenSubagent { subagent: SubagentId, title: String },
    /// In the proposal tab.
    OpenProposal { proposal: ProposalId },
    /// From the menu of an issue or a pull request the chat names.
    GoToWorkspace { workspace: WorkspaceId },
    /// So focus can go back where it was.
    FindClosed,
}
