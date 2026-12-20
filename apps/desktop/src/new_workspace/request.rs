use client_core::FileToSend;
use protocol::attachment::Attachment;
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::Effort;
use protocol::model::{AgentKind, ModelName, NewWorkspaceDraftToKeep, ProjectId};
use protocol::prompt::{Prompt, says_or_carries};

#[derive(Debug)]
pub struct Request {
    pub project: ProjectId,
    /// Sent once the workspace is made, unless [`Request::has_prompt`] says there's nothing. Its files are the ones
    /// the dialog had, to give back.
    pub prompt: Prompt<FileToSend>,
    /// Files the hub keeps for the dialog that hadn't been read back yet, which come before the prompt's.
    pub coming_back: Vec<Attachment>,
    pub agent: AgentKind,
    /// `None` for what the agent starts a chat with.
    pub model: Option<ModelName>,
    pub effort: Option<Effort>,
    /// `None` for the mode the agent starts a chat in.
    pub mode: Option<ApprovalMode>,
    /// What the dialog keeps, not what it shows, so its model and effort are `None` unless one was picked or kept.
    pub made_of: NewWorkspaceDraftToKeep,
}

impl Request {
    /// The hub refuses any file it carries, since only the dialog gives the hub its files.
    #[cfg(any(test, feature = "testing"))]
    pub fn new(
        project: ProjectId,
        prompt: Prompt<FileToSend>,
        agent: AgentKind,
        (model, effort): (Option<ModelName>, Option<Effort>),
        mode: Option<ApprovalMode>,
    ) -> Self {
        let made_of = NewWorkspaceDraftToKeep {
            agent: Some(agent),
            repository_id: None,
            project_id: Some(project.clone()),
            text: prompt.text.clone(),
            files: prompt.files.iter().map(|file| file.attachment.id.clone()).collect(),
            model: model.clone(),
            effort: effort.clone(),
            mode,
            provider: None,
        };
        let coming_back = Vec::new();
        Self { project, prompt, coming_back, agent, model, effort, mode, made_of }
    }

    pub fn has_prompt(&self) -> bool {
        says_or_carries(&self.prompt.text, self.coming_back.len() + self.prompt.files.len())
    }
}
