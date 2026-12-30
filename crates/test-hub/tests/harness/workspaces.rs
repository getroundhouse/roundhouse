#![cfg(test)]

use client_core::runtime::AppTasks;
use client_core::{DraftChange, Hub};
use protocol::client::new_workspace::NewWorkspaceCreate;
use protocol::client::workspaces::{WorkspaceArchive, WorkspaceRegenerateTitle, WorkspaceRestore, WorkspacesClient};
use protocol::client::{ClientRequest, ErrorCode};
use protocol::model::{NewWorkspaceDraftToKeep, ProjectId, WorkspaceStatus};
use protocol::worker::{NamesGitHas, NamesGitHasReply, PrepareWorkspace};
use test_hub::{HeldList, TestHub, block_on};

fn creation(project: ProjectId) -> NewWorkspaceCreate {
    client_core::new_workspace_request(
        NewWorkspaceDraftToKeep { project_id: Some(project), ..Default::default() },
        None,
    )
}

#[test]
fn workspace_commands_finish_even_when_the_directory_is_held() {
    let hub = TestHub::scripted();
    let request = creation(hub.project("maple"));
    let held = &hub.wire().held_workspaces;
    held.hold();
    let client = hub.connect("desktop").unwrap();
    let app = Hub::caught_up_on(&client);
    let feed = app.records().unwrap();
    waiting::thread::wait("hub records and the pending directory", || feed.connected() && held.held() == 1);
    assert!(!feed.snapshot().workspaces_loaded());
    held.let_go();
    waiting::thread::wait("the first directory", || feed.snapshot().workspaces_loaded());
    assert!(feed.snapshot().workspaces().is_empty());

    held.hold();
    let made = app.send(|api: WorkspacesClient| api.create(request)).wait().unwrap().into_result().unwrap();
    let id = made.workspace.id;
    assert_eq!(made.workspace.status, WorkspaceStatus::Ready);
    assert_eq!(test_hub::listed_chat(&client, &made.first_chat).workspace_id, id);
    let status = || feed.snapshot().workspace(&id).map(|workspace| workspace.status);
    waiting::thread::wait("the held creation", || held.held() == 1);
    assert_eq!(status(), None);
    held.let_go();
    waiting::thread::wait("the creation", || status() == Some(WorkspaceStatus::Ready));

    let renamed = app.send(|api: WorkspacesClient| api.regenerate_title(WorkspaceRegenerateTitle { id: id.clone() }));
    assert_eq!(renamed.wait().unwrap().into_result().unwrap_err().code, ErrorCode::Conflict);
    for (before, after) in
        [(WorkspaceStatus::Ready, WorkspaceStatus::Archived), (WorkspaceStatus::Archived, WorkspaceStatus::Ready)]
    {
        held.hold();
        if after == WorkspaceStatus::Archived {
            client.workspace_archive(&id, false).unwrap();
        } else {
            client.workspace_restore(&id).unwrap();
        }
        waiting::thread::wait("the held status update", || held.held() == 1);
        assert_eq!(status(), Some(before));
        held.let_go();
        waiting::thread::wait("the changed status", || status() == Some(after));
    }
    for method in ["create", "archive", "restore", "regenerate_title"] {
        assert_eq!(hub.asked().count(&format!("Workspaces.{method}")), 1);
    }
}

fn saving_draft() -> (TestHub, Hub, AppTasks, NewWorkspaceCreate, HeldList) {
    let hub = TestHub::scripted();
    let mut request = creation(hub.project("maple"));
    request.made_of.text = "Count the stations".into();
    let app = Hub::caught_up_on(&hub.connector_with_seven()(&"desktop".into()).unwrap());
    let held = hub.wire().hold(|request| matches!(request, ClientRequest::NewWorkspaceDraftKeep(_)));
    app.drafts().set(DraftChange::NewWorkspace(request.made_of.clone()));
    waiting::thread::wait("the draft to reach the hub", || held.held() == 1);
    let tasks = new_tasks();
    (hub, app, tasks, request, held)
}

#[test]
fn quit_waits_for_the_draft_and_creation_even_after_the_view_leaves() {
    let (hub, app, tasks, request, held) = saving_draft();

    drop(app.create_after_drafts(&tasks, request));
    assert!(!tasks.is_empty());
    assert_eq!(hub.asked().count("Workspaces.create"), 0);
    held.let_go();
    block_on(waiting::task::for_signal("the creation to finish", tasks.wait()));

    assert_eq!(hub.asked().count("Workspaces.create"), 1);
    assert_eq!(hub.workspaces().len(), 1);
}

#[test]
fn reconnecting_while_saving_the_draft_does_not_start_creation_on_either_connection() {
    let (hub, app, tasks, request, held) = saving_draft();
    let made = app.create_after_drafts(&tasks, request);

    app.carry_on_to(&hub.connector_with_seven()(&"desktop".into()).unwrap());
    held.let_go();

    assert_eq!(block_on(waiting::task::for_signal("the refused creation", made)), Err(rrpc::Error::Disconnected));
    assert_eq!(hub.asked().count("Workspaces.create"), 0);
}

#[test]
fn reconnecting_does_not_repeat_archive_and_an_unsupported_restore_leaves_the_workspace_archived() {
    let hub = TestHub::scripted();
    let id = hub.workspace(&hub.project("maple"), "elm");
    let connect = hub.connector_with_seven();
    let app = Hub::caught_up_on(&connect(&"desktop".into()).unwrap());
    hub.wire().disconnect_after_next_seven("Workspaces.archive");

    let archive = app.send(|api: WorkspacesClient| api.archive(WorkspaceArchive { id: id.clone(), force: false }));
    assert_eq!(archive.wait(), Err(rrpc::Error::Disconnected));
    app.carry_on_to(&connect(&"desktop".into()).unwrap());
    hub.wire().omit_next_seven("Workspaces.restore");
    let restore = app.send(|api: WorkspacesClient| api.restore(WorkspaceRestore { id: id.clone() }));
    assert_eq!(restore.wait(), Err(rrpc::Error::Unsupported));

    assert_eq!(hub.workspace_record(&id).status, WorkspaceStatus::Archived);
    assert_eq!(hub.asked().count("Workspaces.archive"), 1);
    assert_eq!(hub.asked().count("Workspaces.restore"), 1);
}

#[test]
fn repeating_create_does_not_move_the_workspace_back_to_its_original_section() {
    use protocol::client::sidebar::{Edit, EditOutcome, SidebarClient};

    let hub = TestHub::scripted();
    let mut request = creation(hub.project("maple"));
    let client = hub.connector_with_seven()(&"desktop".into()).unwrap();
    let app = Hub::caught_up_on(&client);
    let list = client_core::ListWatch::new(app.client::<SidebarClient>().current());
    let edit = |change| app.send(|api: SidebarClient| api.edit(change)).wait().unwrap();
    let created = edit(Edit::Create { name: "Delivery".into(), icon: None });
    let EditOutcome::Created { id } = created else { panic!("expected a section") };
    request.section = Some(id);
    let make = || app.send(|api: WorkspacesClient| api.create(request.clone())).wait().unwrap().into_result().unwrap();
    let workspace = make().workspace.id;
    let members = || list.fresh().unwrap().and_then(|s| s.sections.first().map(|section| section.workspaces.clone()));
    waiting::thread::wait("created in Delivery", || members().as_deref() == Some(std::slice::from_ref(&workspace)));
    assert_eq!(edit(Edit::Move { workspace: workspace.clone(), section: None }), EditOutcome::Applied);
    waiting::thread::wait("moved out of Delivery", || members() == Some(vec![]));
    assert_eq!(make().workspace.id, workspace);
    assert_eq!(members(), Some(vec![]));
}

fn new_tasks() -> AppTasks {
    block_on(async { AppTasks::new(tokio::runtime::Handle::current()) })
}

#[test]
fn a_workspace_shows_under_the_id_its_client_chose_while_its_still_being_made() {
    let hub = TestHub::scripted();
    let project = hub.project("maple");
    let request = creation(project.clone());
    let app = Hub::caught_up_on(&hub.connector_with_seven()(&"desktop".into()).unwrap());
    let feed = app.records().unwrap();
    waiting::thread::wait("the first list", || feed.connected());
    let id = request.workspace_id.clone();
    assert_ne!(id, creation(project).workspace_id);
    assert_ne!(id.as_str(), request.client_request_id.as_str());
    let (answer, pending) = tokio::sync::oneshot::channel();
    let first_check = parking_lot::Mutex::new(Some(pending));
    hub.on_worker_request(move |_: &NamesGitHas| first_check.lock().take().map(test_hub::WorkerAnswer::Later));
    let making = hub.hold_worker().of::<PrepareWorkspace>();

    let tasks = new_tasks();
    let made = app.create_after_drafts(&tasks, request);
    let status = || feed.snapshot().workspace(&id).map(|workspace| workspace.status);
    waiting::thread::wait("its first record", || status() == Some(WorkspaceStatus::Creating));
    let first = feed.snapshot().workspace(&id).unwrap().name.clone();
    let names = hub::workspace_names().iter().map(|name| (*name).to_string()).collect();
    answer.send(Ok(NamesGitHasReply { names })).unwrap();
    let numbered = format!("{first}-2");
    waiting::thread::wait("the same workspace with its next name", || {
        let snapshot = feed.snapshot();
        matches!(snapshot.workspaces(), [row] if row.id == id && row.name == numbered && row.status == WorkspaceStatus::Creating)
    });
    making.release();
    let made = block_on(waiting::task::for_signal("the creation", made)).unwrap().into_result().unwrap();

    assert_eq!(made.workspace.id, id);
    assert_eq!(made.workspace.name, numbered);
    waiting::thread::wait("the ready workspace", || status() == Some(WorkspaceStatus::Ready));
}

#[test]
fn reconnecting_as_the_same_device_keeps_the_old_directory_until_the_new_list_arrives() {
    let first = TestHub::new();
    let second = TestHub::new();
    let project = second.project("maple");
    let oak = second.workspace(&project, "oak");
    let elm = second.workspace(&project, "elm");
    second.update_workspace(&elm, |row| row.created_at_ms = 1);

    let old = first.workspace(&first.project("aspen"), "ash");
    assert_eq!(old, oak);
    let dial = |hub: &TestHub| hub.connector_with_seven_as("same-device")(&"desktop".into()).unwrap();
    let app = Hub::caught_up_on(&dial(&first));
    let feed = app.records().unwrap();
    waiting::thread::wait("the original workspace", || feed.snapshot().workspace(&old).is_some());
    let held = &second.wire().held_workspaces;
    held.hold();
    app.carry_on_to(&dial(&second));
    waiting::thread::wait("the new hub's list to arrive", || held.held() == 1 && feed.connected());
    let pending = feed.snapshot();
    assert_eq!(pending.workspace(&old).unwrap().name, "ash");

    held.let_go();
    waiting::thread::wait("the new directory", || feed.snapshot().workspace(&elm).is_some());
    let snapshot = feed.snapshot();
    let [first, second] = snapshot.workspaces() else { panic!("expected two workspaces") };
    assert_eq!((&first.id, &second.id), (&elm, &oak));
    assert_eq!(second.name, "oak");
}

#[test]
fn reconnecting_as_another_device_forgets_the_previous_directory_before_the_new_list_arrives() {
    let first = TestHub::new();
    let id = first.workspace(&first.project("aspen"), "ash");
    let app = Hub::caught_up_on(&first.connect("desktop").unwrap());
    let feed = app.records().unwrap();
    let _detail = feed.follow_workspace(&id);
    let _terminals = feed.follow_terminals(&id);
    waiting::thread::wait("the original workspace and its pane", || {
        let snapshot = feed.snapshot();
        snapshot.workspace(&id).is_some() && snapshot.workspace_detail(&id).is_some() && snapshot.terminals_loaded(&id)
    });

    let second = TestHub::new();
    let detail = second.wire().hold_seven_requests("Workspaces.detail");
    let terminals = second.wire().hold_seven_requests("Workspaces.terminals");
    let held = &second.wire().held_workspaces;
    held.hold();
    app.carry_on_to(&second.connector_with_seven_as("another-device")(&"desktop".into()).unwrap());
    waiting::thread::wait("the new connection and its pending directory", || feed.connected() && held.held() == 1);
    waiting::thread::wait("the previous device’s records to leave", || {
        let snapshot = feed.snapshot();
        !snapshot.workspaces_loaded() && snapshot.workspace_detail(&id).is_none() && !snapshot.terminals_loaded(&id)
    });
    assert!(feed.snapshot().workspace(&id).is_none());

    detail.let_go();
    terminals.let_go();
    held.let_go();
    waiting::thread::wait("the new directory", || feed.snapshot().workspaces_loaded());
    assert!(feed.snapshot().workspaces().is_empty());
}
