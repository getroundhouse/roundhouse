use std::path::Path;
use std::sync::Arc;

use client_core::Connection;
use protocol::client::chat_drafts::{ChatDraftsClient, KeptDecision, KeptDraft};
use protocol::client::chat_lists::{ChatRow, WorkspaceIndex, WorkspaceRow};
use protocol::client::chats::{ChatCreate, ChatsClient, InitialSettings};
use protocol::client::new_workspace::NewWorkspaceMade;
use protocol::client::projects::ProjectsClient;
use protocol::client::records::{AddTo, ProjectAdd, ProjectAddition, RepositoryChoice};
use protocol::client::workspaces::{WorkspaceDetail, WorkspacesClient};
use protocol::model::{
    AgentKind, ApprovalId, ChatId, DiffComment, DraftToKeep, NewWorkspaceDraftToKeep, Project, ProjectId, Terminal,
    Workspace, WorkspaceId, WorkspaceStatus,
};

#[expect(clippy::unwrap_used, reason = "a fixture must have a valid checkout and hub")]
pub fn add_checkout(client: &Connection, path: &Path) -> Project {
    let path = path.canonicalize().unwrap();
    let checkout = path.to_str().unwrap();
    let records = client.records().unwrap();
    if let Some(project) = records.projects.into_iter().find(|p| p.origin.checkout() == Some(checkout)) {
        return project;
    }

    let request = ProjectAdd {
        client_request_id: client_core::new_request_id(),
        project: AddTo::New { name: path.file_name().unwrap().to_string_lossy().into_owned() },
        repositories: vec![RepositoryChoice::Folder { path: checkout.to_owned() }],
        clones: None,
    };
    let added = add_project(client, request).unwrap();
    let id = added.added.unwrap_or_else(|| panic!("checkout add failed: {:?}", added.steps));
    client.records().unwrap().projects.into_iter().find(|p| p.id == id).unwrap()
}

pub fn add_project(client: &Connection, plan: ProjectAdd) -> client_core::Result<ProjectAddition> {
    Ok(client.send(|api: ProjectsClient| api.add(plan)).wait()?.into_result()?)
}

pub fn create_workspace(client: &Connection, project: &ProjectId) -> client_core::Result<Workspace> {
    let draft = NewWorkspaceDraftToKeep { project_id: Some(project.clone()), ..Default::default() };
    Ok(create_from_draft(client, draft)?.workspace)
}

pub fn create_from_draft(client: &Connection, draft: NewWorkspaceDraftToKeep) -> client_core::Result<NewWorkspaceMade> {
    let request = client_core::new_workspace_request(draft, None);
    Ok(client.send(|api: WorkspacesClient| api.create(request)).wait()?.into_result()?)
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn listed_workspaces(client: &Connection) -> WorkspaceIndex {
    client.snapshot(|api: WorkspacesClient| api.list().snapshot()).unwrap()
}

pub fn active_workspaces(client: &Connection) -> Vec<Arc<WorkspaceRow>> {
    let mut rows = listed_workspaces(client).workspaces;
    rows.retain(|row| row.status != WorkspaceStatus::Archived);
    rows.sort_unstable_by(|a, b| a.oldest_first(b));
    rows
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn workspace_detail(client: &Connection, workspace: &WorkspaceId) -> WorkspaceDetail {
    client.snapshot(|api: WorkspacesClient| api.detail(workspace.clone()).snapshot()).unwrap()
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn listed_terminals(client: &Connection, workspace: &WorkspaceId) -> Vec<Terminal> {
    client.snapshot(|api: WorkspacesClient| api.terminals(workspace.clone()).snapshot()).unwrap().terminals
}

pub fn listed_comments(client: &Connection, workspace: &WorkspaceId) -> Vec<DiffComment> {
    workspace_detail(client, workspace).comments
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn listed_chats(client: &Connection, workspace: &WorkspaceId) -> Vec<ChatRow> {
    client.snapshot(|api: ChatsClient| api.list(workspace.clone()).snapshot()).unwrap().chats
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn composer_draft(client: &Connection, id: &ChatId) -> KeptDraft {
    client.snapshot(|api: ChatDraftsClient| api.composer(id.clone()).snapshot()).unwrap()
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn decision_draft(client: &Connection, id: &ChatId, approval: &ApprovalId) -> KeptDecision {
    client.snapshot(|api: ChatDraftsClient| api.decision(id.clone(), approval.clone()).snapshot()).unwrap()
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a working clock and hub")]
pub fn save_composer(client: &Connection, id: &ChatId, draft: DraftToKeep) -> KeptDraft {
    use std::time::{SystemTime, UNIX_EPOCH};
    let typed = i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap();
    client
        .send(|api: ChatDraftsClient| api.save_composer(id.clone(), client_core::new_request_id(), draft, typed))
        .wait()
        .unwrap()
        .unwrap()
}

#[expect(clippy::unwrap_used, reason = "a fixture needs the hub to accept its chat")]
pub fn create_chat(client: &Connection, workspace: &WorkspaceId, agent: AgentKind) -> ChatId {
    let id = ChatId::from(client_core::new_request_id().as_str());
    let request = ChatCreate {
        id: id.clone(),
        request_id: client_core::new_request_id(),
        workspace_id: workspace.clone(),
        agent,
        settings: InitialSettings::default(),
    };
    client.send(|api: ChatsClient| api.create(request)).wait().unwrap().unwrap();
    id
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn related_records(client: &Connection, id: &ChatId) -> protocol::client::related_records::Snapshot {
    client.snapshot(|api: protocol::client::transcripts::TranscriptsClient| api.related(id.clone()).snapshot()).unwrap()
}
