#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Composer,
    NewWorkspace,
    QueuedPrompt,
    DiffComment,
    Answer,
    ProposalNote,
    ProposalAnswer,
    /// Another app's field, held to with the right Command key.
    OtherApp,
}

impl Place {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Place::Composer => "composer",
            Place::NewWorkspace => "new_workspace",
            Place::QueuedPrompt => "queued_prompt",
            Place::DiffComment => "diff_comment",
            Place::Answer => "answer",
            Place::ProposalNote => "proposal_note",
            Place::ProposalAnswer => "proposal_answer",
            Place::OtherApp => "other_app",
        }
    }
}
