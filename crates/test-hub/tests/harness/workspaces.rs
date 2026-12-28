#![cfg(test)]

use client_core::runtime::AppTasks;
use client_core::{DraftChange, Hub};
use protocol::client::new_workspace::NewWorkspaceCreate;
use protocol::client::workspaces::{WorkspaceArchive, WorkspaceRegenerateTitle, WorkspaceRestore};
use protocol::client::{ClientRequest, ErrorCode};
use protocol::model::{NewWorkspaceDraftToKeep, ProjectId, WorkspaceStatus};
use protocol::worker::PrepareWorkspace;
use test_hub::{HeldList, TestHub, block_on};

fn creation(project: ProjectId) -> NewWorkspaceCreate {
    NewWorkspaceCreate {
        section: None,
        made_of: NewWorkspaceDraftToKeep { project_id: Some(project), ..Default::default() },
        client_request_id: client_core::new_request_id(),
        workspace_id: None,
    }
}

#[test]
fn replies_on_seven_update_the_original_feed_even_while_workspace_notices_are_held() {
    let hub = TestHub::scripted();
    let request = creation(hub.project("maple"));
    let client = hub.connector_with_seven()(&"desktop".into()).unwrap();
    let app = Hub::caught_up_on(&client);
    let feed = app.records().unwrap();
    waiting::thread::wait("the first list", || feed.connected());
    hub.wire().held_workspaces.hold();

    let made = app.create_workspace(request).wait().unwrap().into_result().unwrap();
    let id = made.workspace.id;
    assert_eq!(feed.snapshot().workspace(&id).unwrap().status, WorkspaceStatus::Ready);
    assert_eq!(feed.snapshot().session(&made.session.id).unwrap().workspace_id, id);
    let renamed = app.send_workspace(|api| api.regenerate_title(WorkspaceRegenerateTitle { id: id.clone() }));
    assert_eq!(renamed.wait().unwrap().into_result().unwrap_err().code, ErrorCode::Conflict);

    client.workspace_archive(&id, false).unwrap();
    assert_eq!(feed.snapshot().workspace(&id).unwrap().status, WorkspaceStatus::Archived);
    client.workspace_restore(&id).unwrap();
    assert_eq!(feed.snapshot().workspace(&id).unwrap().status, WorkspaceStatus::Ready);
    hub.wire().held_workspaces.let_go();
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
fn a_lost_archive_reply_never_replays_and_an_unsupported_restore_leaves_the_workspace_archived() {
    let hub = TestHub::scripted();
    let id = hub.workspace(&hub.project("maple"), "elm");
    let connect = hub.connector_with_seven();
    let app = Hub::caught_up_on(&connect(&"desktop".into()).unwrap());
    hub.wire().disconnect_after_next_seven("Workspaces.archive");

    let archive = app.send_workspace(|api| api.archive(WorkspaceArchive { id: id.clone(), force: false }));
    assert_eq!(archive.wait(), Err(rrpc::Error::Disconnected));
    app.carry_on_to(&connect(&"desktop".into()).unwrap());
    hub.wire().omit_next_seven("Workspaces.restore");
    let restore = app.send_workspace(|api| api.restore(WorkspaceRestore { id: id.clone() }));
    assert_eq!(restore.wait(), Err(rrpc::Error::Unsupported));

    assert_eq!(hub.workspace_record(&id).status, WorkspaceStatus::Archived);
    assert_eq!(hub.asked().count("Workspaces.archive"), 1);
    assert_eq!(hub.asked().count("Workspaces.restore"), 1);
}

#[test]
fn creating_in_a_section_places_the_workspace_once_even_if_the_reply_is_lost() {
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
    let make = || app.create_workspace(request.clone()).wait().unwrap().into_result().unwrap();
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
    let mut request = creation(hub.project("maple"));
    let app = Hub::caught_up_on(&hub.connector_with_seven()(&"desktop".into()).unwrap());
    let feed = app.records().unwrap();
    waiting::thread::wait("the first list", || feed.connected());
    let id = app.new_workspace_id().expect("this hub takes one");
    assert_ne!(app.new_workspace_id().as_ref(), Some(&id), "another each time");
    request.workspace_id = Some(id.clone());
    let making = hub.hold_worker().of::<PrepareWorkspace>();

    let tasks = new_tasks();
    let made = app.create_after_drafts(&tasks, request);
    let status = || feed.snapshot().workspace(&id).map(|workspace| workspace.status);
    waiting::thread::wait("its first record", || status() == Some(WorkspaceStatus::Creating));
    making.release();
    let made = block_on(waiting::task::for_signal("the creation", made)).unwrap().into_result().unwrap();

    assert_eq!((&made.workspace.id, &made.session.workspace_id), (&id, &id));
    assert_eq!(status(), Some(WorkspaceStatus::Ready));
}

#[test]
fn an_older_hub_is_offered_no_workspace_id_and_goes_on_choosing_each() {
    let hub = TestHub::scripted();
    let request = creation(hub.project("maple"));
    let connect = hub.connector_with_seven();
    let app = Hub::caught_up_on(&connect(&"desktop".into()).unwrap());
    let chosen = NewWorkspaceCreate { workspace_id: app.new_workspace_id(), ..request.clone() };
    assert!(chosen.workspace_id.is_some());

    hub.wire().before_chosen_workspace_ids();
    app.carry_on_to(&connect(&"desktop".into()).unwrap());
    let tasks = new_tasks();
    let ask = |request| block_on(waiting::task::for_signal("the answer", app.create_after_drafts(&tasks, request)));

    assert_eq!(app.new_workspace_id(), None);
    let refused = Err(rrpc::Error::Disconnected);
    assert_eq!(app.create_workspace(chosen.clone()).wait(), refused, "chosen for the hub that was there before");
    assert_eq!(ask(chosen), refused);
    assert_eq!(hub.asked().count("Workspaces.create"), 0);
    let made = ask(request).unwrap().into_result().unwrap();
    assert_eq!(hub.workspace_record(&made.workspace.id).status, WorkspaceStatus::Ready);
}
