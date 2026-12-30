#![cfg(test)]

use std::sync::Arc;

use client_core::this_device::Preferences;
use client_dial::PairedHub;
use gpui_kit::{ElementId, GestureTuning, TestAppContext, TouchPhase, point, px};
use mobile::{MemoryVault, Vault as _};
use protocol::model::{AgentKind, GitFile, GitStatus, HubKey, WorkspaceId, WorkspaceStatus};
use protocol::pairing::PairingLink;
use test_hub::{TestHub, Turn, WorkerAnswer};

use crate::support::{Phone, TestDaemon, a_workspace, asleep, den};

#[gpui_kit::test]
fn a_project_link_scrolls_the_workspace_list_to_an_empty_project(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let home = a_workspace(&hub);
    for i in 0..16 {
        let project = hub.project(&format!("track-{i}"));
        hub.workspace(&project, "changes");
    }
    let project = hub.project("yards");
    let link = protocol::link::Link::Project(project.clone());
    let prompt = test_hub::events::user_prompt(&format!("[Yards]({link})"));
    hub.chat(&home.id, Turn::Idle, vec![prompt]);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&home);
    phone.tap_starting("chip/roundhouse://project/");
    let heading = ElementId::Name(format!("project-{project}").into());
    assert!(phone.chat_shown().is_none());
    let list = phone.bounds("workspaces");
    let revealed = phone.bounds(heading.clone());
    assert!(list.contains(&revealed.center()), "heading {revealed:?} outside list {list:?}");

    let at = list.center();
    let down = at + point(px(0.0), px(160.0));
    phone.touch(TouchPhase::Started, at);
    phone.touch(TouchPhase::Moved, down);
    phone.touch(TouchPhase::Ended, down);
    assert!(phone.bounds(heading).top() > revealed.top());
}

#[gpui_kit::test]
fn opens_on_pairing_and_pairs_from_a_link_the_phone_opens(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let mut phone = Phone::unpaired(cx);
    assert!(phone.has("pair"));

    phone.links.send("roundhouse://pair?not-a-real-link".into()).unwrap();
    phone.wait("pairing to fail", |phone| phone.has("pairing-failed"));
    assert!(phone.vault.load().all().is_empty());

    // What the Camera app opens.
    phone.links.send(daemon.pairing_link()).unwrap();
    phone.wait("the hub's workspaces", |phone| phone.has("hub") && phone.is_connected());
    let devices = daemon.client().device_list().unwrap();
    // The hub lists every client it admits by its key, so only the phone's own line is looked at.
    let named_so: Vec<_> = devices.iter().filter(|d| d.name == "iPhone").map(|d| &d.id).collect();
    assert_eq!(named_so, [&protocol::model::DeviceId::from(phone.vault.key().unwrap().public())]);
}

#[gpui_kit::test]
fn a_link_to_another_hub_adds_it_and_the_hub_switcher_shows_either_while_the_other_stays_connected(
    cx: &mut TestAppContext,
) {
    let daemon = TestDaemon::new();
    let vault = Arc::new(MemoryVault::default());
    vault.keep(asleep());
    let mut phone = Phone::open(cx, vault, Preferences::in_memory());
    let link = daemon.pairing_link();
    let paired = PairingLink::parse(&link).unwrap();
    let key = HubKey::from(paired.hub_key.clone());

    phone.links.send(link).unwrap();
    phone.wait("the new hub's workspaces", |phone| phone.has("hub") && phone.is_connected());
    let kept = phone.vault.load();
    let keys: Vec<_> = kept.all().iter().map(|hub| &hub.hub_key).collect();
    assert_eq!(keys, [&asleep().hub_key, &key]);
    assert_eq!(kept.shown().map(|hub| &hub.hub_key), Some(&key));

    phone.tap("settings");
    phone.tap("show-performance-stats");
    phone.tap("Network");
    phone.tap("playback");
    assert!(phone.has_control("Resume"));

    phone.tap("hubs");
    phone.choose(&asleep().hub_name);
    assert_eq!(phone.hub_shown(), Some(asleep().hub_key));
    assert!(!phone.is_connected());
    assert_eq!(phone.vault.load().shown().map(|hub| &hub.hub_key), Some(&asleep().hub_key));
    assert!(phone.has("traffic-chart"));
    assert!(phone.has_control("Pause"));

    phone.tap("hubs");
    phone.choose(&paired.hub_name);
    assert_eq!(phone.hub_shown(), Some(key));
    assert!(phone.is_connected(), "connected while the other showed");
    assert!(phone.has("traffic-chart"));
}

#[gpui_kit::test]
fn pairs_from_a_pasted_link(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let mut phone = Phone::unpaired(cx);

    phone.type_into("pairing-link", &daemon.pairing_link());
    phone.tap("pair");

    phone.wait("the hub's workspaces", |phone| phone.has("hub") && phone.is_connected());
    assert!(phone.vault.load().shown().is_some());
}

// Pair over iroh so that only a sample from the paired hub's path can make the graph respond.
#[gpui_kit::test]
fn tapping_the_paired_hubs_rtt_pauses_performance_stats_and_dragging_keeps_the_playback_state(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let mut phone = Phone::paired(cx, &daemon);
    phone.wait("the connection to catch up", |p| p.is_connected());
    phone.tap("settings");
    phone.tap("show-performance-stats");
    phone.tap("Network");
    assert!(phone.has_control("Pause"));
    assert!(!phone.has("connection-destination"));
    let name = phone.vault.load().shown().unwrap().hub_name.clone();
    phone.tap("Hub connection");
    phone.wait("the paired hub in Performance Stats", |phone| phone.has_control(&format!("Connected to {name}")));
    assert!(!phone.has("relay-hostname"));
    phone.tap("Network");

    let at = phone.bounds("performance-chart").center();
    phone.touch(TouchPhase::Started, at);
    assert!(phone.has_control("Pause"));
    phone.touch(TouchPhase::Ended, at);
    assert!(phone.has_control("Resume"));

    phone.tap("Hub connection");
    assert!(phone.has_control("Resume"));
    phone.tap("Network");
    let hold_and_drag = |phone: &mut Phone<'_>| {
        let across = at + point(px(48.0), px(0.0));
        phone.touch(TouchPhase::Started, at);
        phone.cx.executor().advance_clock(GestureTuning::default().long_press_duration);
        phone.frame();
        phone.touch(TouchPhase::Moved, across);
        phone.touch(TouchPhase::Ended, across);
    };
    hold_and_drag(&mut phone);
    assert!(phone.has_control("Resume"));
    phone.tap("playback");
    hold_and_drag(&mut phone);
    assert!(phone.has_control("Pause"));

    phone.tap("playback");
    phone.tap("hide-performance-stats");
    phone.tap("settings");
    phone.tap("show-performance-stats");
    assert!(!phone.has("traffic-chart"));
    assert!(phone.has_control("Pause"));
}

/// The test hub has a provider besides `local`, so the phone offers where it runs.
#[gpui_kit::test]
fn starts_a_workspace_on_the_provider_chosen_and_opens_its_chat(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let project = hub.project("signals");
    let mut phone = Phone::open_on(cx, &hub);
    phone.wait("the connection", |phone| phone.is_connected());

    phone.tap("new-workspace");
    let row = ElementId::Name(format!("repo-{project}").into());
    phone.wait("the repository", |phone| phone.has(row.clone()) && phone.has("runs-on"));
    phone.tap("runs-on");
    phone.tap("provider-remote");
    let directory = hub.wire().held_workspaces.clone();
    directory.hold();
    phone.tap(row);

    phone.wait("the new chat before its row arrives", |phone| {
        directory.held() > 0 && phone.has("composer") && phone.transcript_shown()
    });
    directory.let_go();
    let made = hub.workspaces();
    assert_eq!(made.iter().map(|w| w.provider.as_str()).collect::<Vec<_>>(), ["remote"]);
    phone.send("started from the phone");
    phone.wait("the agent's answer", |phone| phone.assistant_text().contains("echo: started from the phone"));
}

#[gpui_kit::test]
fn a_workspace_in_a_project_with_two_repositories_uses_the_one_tapped(cx: &mut TestAppContext) {
    use protocol::client::new_workspace::NewWorkspaceCreate;
    use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
    let hub = TestHub::scripted();
    let client = hub.connector_with_seven()(&"desktop".into()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let choices = ["api", "web"].map(|name| {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.join(".git")).unwrap();
        RepositoryChoice::Folder { path: path.to_string_lossy().into_owned() }
    });
    let plan = ProjectAdd {
        client_request_id: client_core::new_request_id(),
        project: AddTo::New { name: "Site".into() },
        repositories: choices.to_vec(),
        clones: None,
    };
    let project = test_hub::add_project(&client, plan).unwrap().added.unwrap();
    let listed = client.records().unwrap();
    let web = listed.repositories.iter().find(|r| r.name == "web").unwrap();
    let mut phone = Phone::open_on(cx, &hub);
    phone.wait("the connection", |phone| phone.is_connected());
    phone.tap("new-workspace");
    let row = ElementId::Name(format!("repository-{}", web.id).into());
    phone.wait("the web repository", |phone| phone.has(row.clone()));
    phone.tap(row);
    phone.wait("the new chat", |phone| phone.has("composer") && phone.transcript_shown());
    let made = hub.workspaces().pop().unwrap();
    assert_eq!(made.project_id, project);
    assert_eq!(made.repository_id.as_ref(), Some(&web.id));
    let (asked,) = hub.asked().last_input::<(NewWorkspaceCreate,)>("Workspaces.create").unwrap();
    assert_eq!(asked.workspace_id, made.id, "the ID the phone chose");
}

/// Making a chat in the older one puts it on top.
#[gpui_kit::test]
fn lists_a_repositorys_workspaces_last_active_first(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let (older, newer) = (hub.workspace(&project, "older"), hub.workspace(&project, "newer"));
    let mut phone = Phone::open_on(cx, &hub);
    let row = |workspace: &WorkspaceId| ElementId::Name(format!("workspace-{workspace}").into());
    phone.wait("both workspaces", |phone| phone.has(row(&older)) && phone.has(row(&newer)));

    test_hub::create_chat(&hub.connect("desktop").unwrap(), &older, AgentKind::Claude);

    let top = |phone: &mut Phone, workspace| phone.bounds(row(workspace)).origin.y;
    phone.wait("the older one on top", |phone| top(phone, &older) < top(phone, &newer));
}

#[gpui_kit::test]
fn forgetting_a_hub_shows_the_next_once_its_forgotten_and_forgetting_the_last_goes_back_to_pairing(
    cx: &mut TestAppContext,
) {
    let hub = TestHub::new();
    let reaches = |kept: &PairedHub| kept.hub_key == den().hub_key;
    let mut phone = Phone::open_on_kept(cx, &hub, &[asleep(), den()], Preferences::in_memory(), reaches);
    phone.wait("the connection", |phone| phone.is_connected());
    phone.tap("hub");
    assert!(phone.has("forget"));

    phone.vault.refuse_to_save(true);
    phone.tap("forget");
    assert!(phone.has("forget") && phone.has("error"), "still on the hub's screen, saying why");
    assert_eq!(phone.vault.load().all().len(), 2);

    phone.vault.refuse_to_save(false);
    phone.tap("forget");
    assert!(phone.has("hub") && !phone.has("error"), "the next hub's workspaces");
    assert_eq!(phone.hub_shown(), Some(asleep().hub_key));
    assert_eq!(phone.vault.load().all(), [asleep()]);

    phone.tap("hub");
    phone.tap("forget");
    assert!(phone.has("pair"));
    assert!(phone.vault.load().all().is_empty());
}

#[gpui_kit::test]
fn archives_a_workspace_from_its_menu_once_asked(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    let row = ElementId::Name(format!("workspace-{}", workspace.id).into());
    phone.wait("the workspace", |phone| phone.has(row.clone()) && phone.is_connected());

    phone.press_long(row.clone());
    phone.choose("Archive");
    assert!(phone.has("action-sheet"), "it asks first");
    phone.tap("action-sheet-cancel");
    assert!(!phone.has("action-sheet") && phone.has(row.clone()), "cancelling leaves it");

    phone.press_long(row.clone());
    phone.choose("Archive");
    phone.tap("archive");

    wait_for_archive(&mut phone, &hub, &workspace.id, &row);
}

#[gpui_kit::test]
fn archiving_a_workspace_with_uncommitted_work_asks_again_before_losing_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    // As the worker finds a file written in the worktree and not committed.
    hub.on_worker_request(|_: &protocol::worker::GitStatus| {
        let unsaved = GitFile { path: "unsaved.txt".into(), orig_path: None, status: "??".into() };
        let status = GitStatus { files: vec![unsaved], ..GitStatus::default() };
        Some(WorkerAnswer::Now(Ok(status)))
    });
    let mut phone = Phone::open_on(cx, &hub);
    let row = ElementId::Name(format!("workspace-{}", workspace.id).into());
    phone.wait("the workspace", |phone| phone.has(row.clone()) && phone.is_connected());

    phone.press_long(row.clone());
    phone.choose("Archive");
    phone.tap("archive");
    phone.wait("it to ask again", |phone| phone.has("archive-anyway"));
    assert_eq!(hub.workspace_record(&workspace.id).status, WorkspaceStatus::Ready, "the first Archive doesn't force");

    phone.tap("archive-anyway");
    wait_for_archive(&mut phone, &hub, &workspace.id, &row);
}

// Even an archive that asks again takes the workspace off the list while the hub checks for uncommitted work.
// The phone can still be showing that list when Archive anyway is tapped.
fn wait_for_archive(phone: &mut Phone<'_>, hub: &TestHub, id: &WorkspaceId, row: &ElementId) {
    phone.wait("the hub to archive the workspace and the phone to take it off the list", |phone| {
        hub.workspace_record(id).status == WorkspaceStatus::Archived && !phone.has(row.clone())
    });
}

#[gpui_kit::test]
fn renames_a_workspace_from_its_menu(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    let row = ElementId::Name(format!("workspace-{}", workspace.id).into());
    phone.wait("the workspace", |phone| phone.has(row.clone()) && phone.is_connected());

    phone.press_long(row.clone());
    phone.choose("Rename…");
    assert!(phone.has("renaming"));
    phone.type_text("Named on the phone");
    phone.tap("rename-confirm");

    phone.wait("the new title", |_| hub.workspace_record(&workspace.id).label() == "Named on the phone");
    assert!(!phone.has("renaming"));
    phone.open_chat(&workspace);
    phone.wait("the header to show the title", |phone| phone.chat_title().as_deref() == Some("Named on the phone"));
    assert_eq!(hub.asked().count("Workspaces.rename"), 1);
}
