#![cfg(test)]

use std::sync::Arc;

use client_core::this_device::Preferences;
use gpui_kit::{ElementId, TestAppContext};
use mobile::{MemoryVault, Vault as _};
use protocol::capability::settings::Settings;
use protocol::model::{AgentKind, HubKey, Workspace, WorkspaceStatus};
use protocol::pairing::PairingLink;

use crate::support::{Phone, TestDaemon, asleep, pair_in};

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

    phone.tap("hubs");
    phone.choose(&asleep().hub_name);
    assert_eq!(phone.hub_shown(), Some(asleep().hub_key));
    assert!(!phone.is_connected());
    assert_eq!(phone.vault.load().shown().map(|hub| &hub.hub_key), Some(&asleep().hub_key));

    phone.tap("hubs");
    phone.choose(&paired.hub_name);
    assert_eq!(phone.hub_shown(), Some(key));
    assert!(phone.is_connected(), "connected while the other showed");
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

#[gpui_kit::test]
fn starts_a_workspace_and_opens_its_chat(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let repo = daemon.add_repo();
    let mut phone = Phone::paired(cx, &daemon);
    phone.wait("the connection", |phone| phone.is_connected());

    phone.tap("new-workspace");
    let row = ElementId::Name(format!("repo-{}", repo.id).into());
    phone.wait("the repository", |phone| phone.has(row.clone()));
    phone.tap(row);

    phone.wait("the new workspace's chat", |phone| phone.has("composer") && phone.transcript_shown());
    assert_eq!(daemon.client().workspace_list(false).unwrap().len(), 1);
    phone.send("say:started from the phone");
    phone.wait("the agent's answer", |phone| phone.assistant_text().contains("started from the phone"));
}

/// Making a chat in the older one puts it on top.
#[gpui_kit::test]
fn lists_a_repositorys_workspaces_last_active_first(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let (client, repo) = (daemon.client(), daemon.add_repo());
    let older = client.workspace_create(&repo.id, None, None, None).unwrap();
    let newer = client.workspace_create(&repo.id, None, None, None).unwrap();
    let mut phone = Phone::paired(cx, &daemon);
    let row = |workspace: &Workspace| ElementId::Name(format!("workspace-{}", workspace.id).into());
    phone.wait("both workspaces", |phone| phone.has(row(&older)) && phone.has(row(&newer)));

    client.session_create(&older.id, AgentKind::Claude, Settings::default(), None).unwrap();

    let top = |phone: &mut Phone, workspace| phone.bounds(row(workspace)).origin.y;
    phone.wait("the older one on top", |phone| top(phone, &older) < top(phone, &newer));
}

#[gpui_kit::test]
fn forgetting_a_hub_shows_the_next_once_its_forgotten_and_forgetting_the_last_goes_back_to_pairing(
    cx: &mut TestAppContext,
) {
    let daemon = TestDaemon::new();
    let vault = Arc::new(MemoryVault::default());
    vault.keep(asleep());
    pair_in(&vault, &daemon);
    let mut phone = Phone::open(cx, vault, Preferences::in_memory());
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
    let daemon = TestDaemon::new();
    let workspace = daemon.workspace();
    let mut phone = Phone::paired(cx, &daemon);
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

    phone.wait("the workspace to go from the list", |phone| !phone.has(row.clone()));
    let archived = daemon.client().workspace_list(true).unwrap().into_iter().find(|w| w.id == workspace.id).unwrap();
    assert!(matches!(archived.status, WorkspaceStatus::Archiving | WorkspaceStatus::Archived));
}

#[gpui_kit::test]
fn archiving_a_workspace_with_uncommitted_work_asks_again_before_losing_it(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let workspace = daemon.workspace();
    let mut phone = Phone::paired(cx, &daemon);
    let row = ElementId::Name(format!("workspace-{}", workspace.id).into());
    phone.wait("the workspace", |phone| phone.has(row.clone()) && phone.is_connected());
    let status = || daemon.client().workspace_list(true).unwrap().into_iter().find(|w| w.id == workspace.id).unwrap();
    let worktree = status().path.expect("a ready workspace has its worktree");
    std::fs::write(std::path::Path::new(&worktree).join("unsaved.txt"), "work in progress").unwrap();

    phone.press_long(row.clone());
    phone.choose("Archive");
    phone.tap("archive");
    phone.wait("it to ask again", |phone| phone.has("archive-anyway"));
    assert_eq!(status().status, WorkspaceStatus::Ready, "the first Archive doesn't force");

    phone.tap("archive-anyway");
    phone.wait("the workspace to go from the list", |phone| !phone.has(row.clone()));
    assert!(matches!(status().status, WorkspaceStatus::Archiving | WorkspaceStatus::Archived));
}

#[gpui_kit::test]
fn renames_a_workspace_from_its_menu(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let workspace = daemon.workspace();
    let mut phone = Phone::paired(cx, &daemon);
    let row = ElementId::Name(format!("workspace-{}", workspace.id).into());
    phone.wait("the workspace", |phone| phone.has(row.clone()) && phone.is_connected());

    phone.press_long(row.clone());
    phone.choose("Rename…");
    assert!(phone.has("renaming"));
    phone.type_text("Named on the phone");
    phone.tap("rename-confirm");

    phone.wait("the new name", |_| {
        daemon.client().workspace_list(false).unwrap().iter().any(|w| w.label() == "Named on the phone")
    });
    assert!(!phone.has("renaming"));
}
