use std::path::Path;

use client_core::Connection;
use protocol::client::projects::ProjectsClient;
use protocol::client::records::{AddTo, ProjectAdd, ProjectAddition, RepositoryChoice};
use protocol::model::{
    DiffComment, NewWorkspaceDraftToKeep, Project, ProjectId, Session, SessionId, Workspace, WorkspaceId,
    WorkspaceStatus,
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
    Ok(client.new_workspace_create(&draft, client_core::new_request_id())?.workspace)
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn active_workspaces(client: &Connection) -> Vec<Workspace> {
    client.records().unwrap().workspaces.into_iter().filter(|w| w.status != WorkspaceStatus::Archived).collect()
}

#[expect(clippy::unwrap_used, reason = "a fixture must refer to a listed chat")]
pub fn listed_session(client: &Connection, id: &SessionId) -> Session {
    client.records().unwrap().sessions.into_iter().find(|session| &session.id == id).unwrap()
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn listed_sessions(client: &Connection, workspace: &WorkspaceId) -> Vec<Session> {
    client.records().unwrap().sessions.into_iter().filter(|s| &s.workspace_id == workspace).collect()
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn listed_comments(client: &Connection, workspace: &WorkspaceId) -> Vec<DiffComment> {
    client.records().unwrap().comments.into_iter().filter(|c| &c.workspace_id == workspace).collect()
}
