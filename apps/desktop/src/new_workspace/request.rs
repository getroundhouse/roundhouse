use client_core::FileToSend;
use protocol::attachment::Attachment;
#[cfg(any(test, feature = "testing"))]
use protocol::capability::approvals::ApprovalMode;
#[cfg(any(test, feature = "testing"))]
use protocol::capability::settings::Effort;
use protocol::client::new_workspace::NewWorkspaceCreate;
use protocol::model::ProjectId;
#[cfg(any(test, feature = "testing"))]
use protocol::model::{AgentKind, ModelName, NewWorkspaceDraftToKeep};
use protocol::prompt::Prompt;

#[derive(Debug)]
pub struct Request {
    pub project: ProjectId,
    pub creation: NewWorkspaceCreate,
    /// Includes the local files to give back if creation fails.
    pub prompt: Prompt<FileToSend>,
    /// Files the hub keeps for the pane that hadn't been read back yet, which come before the prompt's.
    pub coming_back: Vec<Attachment>,
}

#[cfg(any(test, feature = "testing"))]
impl Request {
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
            model,
            effort,
            mode,
            provider: None,
            level_id: None,
            speed: None,
        };
        let coming_back = Vec::new();
        Self { project, creation: client_core::new_workspace_request(made_of, None), prompt, coming_back }
    }
}
