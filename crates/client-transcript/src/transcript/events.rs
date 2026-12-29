use client_core::FileToSend;
use gpui_kit::FocusHandle;
use protocol::model::{ProposalId, SubagentId};
use protocol::prompt::Prompt;

#[derive(Clone, Debug)]
pub enum TranscriptEvent {
    /// Something failed that the user should hear about.
    Error(String),
    /// What was typed and attached is handed back, to be offered again.
    NotSent { message: String, prompt: Prompt<FileToSend> },
    /// The person wants to change a prompt that didn't get through and send it again.
    Resend(Prompt<FileToSend>),
    /// [`Transcript::chat_view`](super::Transcript::chat_view) or the warning on its tab changed.
    ViewChanged,
    /// The turn ended, so anything derived from the worktree may be out of date.
    TurnEnded,
    /// `left` is the focus of the one that went, if one did, so focus that was in it can move to what's drawn now.
    Asking { left: Option<FocusHandle> },
    /// The person's answer changed, so the hub can keep it: within a moment while it's typed, or at once as something's
    /// chosen or it's answered.
    Answering { at_once: bool },
    /// `title` is what its call says it's for, for a subagent whose record hasn't come.
    OpenSubagent { subagent: SubagentId, title: String },
    /// The person asked to open `proposal` in the proposal tab.
    OpenProposal { proposal: ProposalId },
    /// A chip or the menu of an issue or pull request named this place.
    GoTo(client_ui::Destination),
    /// The find bar closed, so focus can go back where it was.
    FindClosed,
}
