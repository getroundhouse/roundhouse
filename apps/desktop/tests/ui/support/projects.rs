use gpui_kit::{ElementId, SharedString};
use protocol::model::{ProjectId, SessionStatus, WorkspaceId};
use test_hub::TestHub;

pub(crate) fn project_row(repo: &ProjectId) -> ElementId {
    ElementId::Name(SharedString::from(format!("project-{repo}")))
}

/// Each workspace has a chat, which counts as working in it. The projects are in the order the sidebar lists them,
/// and their workspaces from the top of the sidebar down.
pub(crate) fn two_projects_hub() -> (TestHub, [ProjectId; 2], [WorkspaceId; 4]) {
    let hub = TestHub::new();
    let repos = [hub.project("ledger"), hub.project("signals")];
    let [lower, upper] = [with_a_chat(&hub, &repos[0], "lower"), with_a_chat(&hub, &repos[0], "upper")];
    let [last, third] = [with_a_chat(&hub, &repos[1], "last"), with_a_chat(&hub, &repos[1], "third")];
    (hub, repos, [upper, lower, third, last])
}

/// Made after every other in `hub`.
pub(crate) fn with_a_chat(hub: &TestHub, repo: &ProjectId, name: &str) -> WorkspaceId {
    let workspace = hub.workspace(repo, name);
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    workspace
}
