#![cfg(test)]

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use client_core::this_device::Preferences;
use client_dial::PairedHub;
use gpui_kit::{ElementId, TestAppContext};
use mobile::{MemoryVault, Vault as _};
use protocol::model::{HubKey, SessionStatus, Workspace, WorkspaceId};
use test_hub::TestHub;
use test_hub::events::{first_turn, text, user_prompt};

use crate::support::{Phone, TIMEOUT, TestDaemon, a_workspace, den, paired, paired_vault};

fn row(workspace: &Workspace) -> ElementId {
    ElementId::Name(format!("workspace-{}", workspace.id).into())
}

fn kept_in(dir: &Path) -> Preferences {
    Preferences::in_dir(dir, |failure| panic!("{failure}"))
}

fn left_on(workspace: &Workspace, hub: &HubKey, dir: &Path) -> Preferences {
    let mut preferences = kept_in(dir);
    preferences.left_on(Some(hub), Some(&workspace.id));
    preferences.saved().recv_timeout(TIMEOUT).unwrap();
    preferences
}

fn shown(vault: &MemoryVault) -> HubKey {
    vault.load().shown().unwrap().hub_key.clone()
}

fn wait_until_kept(phone: &mut Phone, hub: &HubKey, dir: &Path, workspace: Option<&WorkspaceId>) {
    phone.wait("where it was left to be kept", |_| kept_in(dir).last_workspace(Some(hub)) == workspace);
}

/// Each test app has its own memory, so each time the app opens it has only what was kept.
#[gpui_kit::test]
fn the_app_opens_on_the_chat_it_was_left_on_until_someone_goes_back_to_the_list(
    first: &mut TestAppContext,
    again: &mut TestAppContext,
    after: &mut TestAppContext,
) {
    let (daemon, dir) = (TestDaemon::new(), tempfile::tempdir().unwrap());
    let (vault, workspace) = (paired_vault(&daemon), daemon.workspace());
    let hub = shown(&vault);
    let open = |cx| Phone::open(cx, Arc::clone(&vault), kept_in(dir.path()));
    let mut phone = open(first);
    phone.open_chat(&workspace);
    wait_until_kept(&mut phone, &hub, dir.path(), Some(&workspace.id));

    let mut phone = open(again);
    phone.wait("the chat it was left on", |phone| phone.has("composer") && phone.transcript_shown());
    assert_eq!(phone.chat_title().as_deref(), Some(workspace.label()));

    phone.tap("back");
    assert!(phone.has("return-to-chat"));
    phone.tap("drawer-back");
    let made_since = daemon.client().workspace_create(&workspace.project_id, None, None, None).unwrap();
    phone.wait("the list, with one made since", |phone| phone.has(row(&workspace)) && phone.has(row(&made_since)));
    assert!(!phone.has("composer"), "the records changing doesn't open it again");
    wait_until_kept(&mut phone, &hub, dir.path(), None);

    let mut phone = open(after);
    phone.wait("the list", |phone| phone.is_connected() && phone.has(row(&workspace)));
    assert!(!phone.has("composer"));
}

#[gpui_kit::test]
fn an_app_left_on_a_workspace_archived_since_opens_on_the_list(cx: &mut TestAppContext) {
    let (hub, dir) = (TestHub::new(), tempfile::tempdir().unwrap());
    let workspace = a_workspace(&hub);
    let preferences = left_on(&workspace, &paired().hub_key, dir.path());
    hub.connect("desktop").unwrap().workspace_archive(&workspace.id, false).unwrap();

    let mut phone = Phone::open_on_kept(cx, &hub, &[paired()], preferences, |_| true);

    phone.wait("the list", |phone| phone.is_connected() && phone.has("hub"));
    assert!(!phone.has("composer"));
}

#[gpui_kit::test]
fn what_someone_opened_before_the_hub_was_reached_stays_open(cx: &mut TestAppContext) {
    let (hub, dir) = (TestHub::new(), tempfile::tempdir().unwrap());
    let workspace = a_workspace(&hub);
    let preferences = left_on(&workspace, &paired().hub_key, dir.path());
    let reachable = Arc::new(AtomicBool::new(false));
    let reaches = {
        let reachable = reachable.clone();
        move |_: &PairedHub| reachable.load(Ordering::Relaxed)
    };
    let mut phone = Phone::open_on_kept(cx, &hub, &[paired()], preferences, reaches);
    phone.tap("hub");

    reachable.store(true, Ordering::Relaxed);
    phone.wait("the connection", |phone| phone.is_connected());

    assert!(phone.has("forget"), "the hub's own screen");
    phone.tap("back");
    let made_since = hub.workspace_record(&hub.workspace(&workspace.project_id, "made-since"));
    phone.wait("the list, with one made since", |phone| phone.has(row(&made_since)));
    assert!(!phone.has("composer"), "nor does the records changing open the chat once it's put away");
}

/// The hub is stopped, since the list, which is the way to its screen, isn't where the app was left.
#[gpui_kit::test]
fn forgetting_a_hub_forgets_where_the_app_was_left_on_it_and_pairing_with_another_keeps_it(
    forgetting: &mut TestAppContext,
    pairing: &mut TestAppContext,
) {
    let (mut daemon, other, dir) = (TestDaemon::new(), TestDaemon::new(), tempfile::tempdir().unwrap());
    let (vault, workspace) = (paired_vault(&daemon), daemon.workspace());
    let kept = paired_vault(&daemon);
    let hub = shown(&vault);
    daemon.stop_hub();

    let preferences = left_on(&workspace, &hub, dir.path());
    let mut phone = Phone::open(forgetting, vault, preferences);
    phone.tap("hub");
    phone.tap("forget");
    wait_until_kept(&mut phone, &hub, dir.path(), None);

    let preferences = left_on(&workspace, &shown(&kept), dir.path());
    let mut phone = Phone::open(pairing, kept, preferences);
    phone.links.send(other.pairing_link()).unwrap();
    phone.wait("the other hub", |phone| phone.hub_shown() != Some(hub.clone()) && phone.is_connected());
    assert_eq!(kept_in(dir.path()).last_workspace(Some(&hub)), Some(&workspace.id));
}

#[gpui_kit::test]
fn a_hub_that_caught_up_while_another_showed_opens_where_it_was_left_once_its_shown(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let id = hub.workspace(&project, "ledger");
    hub.chat(&id, SessionStatus::Idle, first_turn(user_prompt("Hello."), [text("hi", "Hi.")]));
    let workspace = hub.workspace_record(&id);
    let mut preferences = Preferences::in_memory();
    preferences.left_on(Some(&paired().hub_key), Some(&workspace.id));
    let reachable = Arc::new(AtomicBool::new(false));
    let mut phone = Phone::open_on_paired_twice(cx, &hub, preferences, reachable.clone());
    phone.tap("hubs");
    phone.choose(&den().hub_name);
    phone.wait("the other hub", |phone| phone.is_connected());
    reachable.store(true, Ordering::Relaxed);
    phone.wait("the first hub, in the background", |phone| phone.is_connected_to(&paired().hub_key));
    assert_eq!(phone.chat_title(), None, "the one shown stays as it was");

    phone.tap("hubs");
    phone.choose(&paired().hub_name);

    assert_eq!(phone.chat_title().as_deref(), Some(workspace.label()));
}
