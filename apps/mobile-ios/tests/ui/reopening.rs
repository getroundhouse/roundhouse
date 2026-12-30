#![cfg(test)]

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use client_core::this_device::Preferences;
use client_dial::PairedHub;
use gpui_kit::{ElementId, TestAppContext};
use mobile::{MemoryVault, Vault as _};
use protocol::model::{HubKey, Workspace, WorkspaceId};
use test_hub::events::{first_turn, text, user_prompt};
use test_hub::{TestHub, Turn};

use crate::support::{Phone, TIMEOUT, TestDaemon, a_workspace, den, paired, paired_vault};

fn row(workspace: &Workspace) -> ElementId {
    ElementId::Name(format!("workspace-{}", workspace.id).into())
}

#[gpui_kit::test]
fn retrying_a_refused_workspace_list_shows_the_directory(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    hub.wire().omit_next_seven("Workspaces.list");
    let mut phone = Phone::open_on(cx, &hub);
    phone.wait("the list failure", |phone| phone.has("retry-workspaces"));
    phone.tap("retry-workspaces");
    phone.wait("the workspace", |phone| phone.has(row(&workspace)));
    assert!(!phone.has("retry-workspaces"));
}

#[gpui_kit::test]
fn a_failed_detail_is_retried_from_the_chat_and_leaves_the_directory_alone(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    hub.wire().omit_next_seven("Workspaces.detail");
    let mut phone = Phone::open_on(cx, &hub);
    phone.wait("the workspace", |phone| phone.is_connected() && phone.has(row(&workspace)));
    phone.tap(row(&workspace));
    phone.wait("the local warning", |phone| phone.has("retry-workspace-detail"));

    phone.tap("back");
    phone.wait("the directory", |phone| phone.has("return-to-chat"));
    assert!(!phone.has("retry-workspaces"));
    phone.tap("return-to-chat");
    phone.tap("retry-workspace-detail");
    phone.wait("the replacement detail read", |phone| {
        hub.asked().count("Workspaces.detail") == 2 && phone.is_connected() && !phone.has("retry-workspace-detail")
    });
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
    let made_since = test_hub::create_workspace(&daemon.client(), &workspace.project_id).unwrap();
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
    hub.connector_with_seven()(&"desktop".into()).unwrap().workspace_archive(&workspace.id, false).unwrap();

    let mut phone = Phone::open_on_kept(cx, &hub, &[paired()], preferences, |_| true);

    phone.wait("the list", |phone| phone.is_connected() && phone.has("workspace-search"));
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

    let held = hub.wire().hold_seven_requests("Workspaces.list");
    reachable.store(true, Ordering::Relaxed);
    phone.wait("the connection before the workspace list", |phone| phone.is_connected() && held.held() > 0);

    assert!(phone.has("forget"), "the hub's own screen");
    phone.tap("back");
    let made_since = hub.workspace_record(&hub.workspace(&workspace.project_id, "made-since"));
    held.let_go();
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
    hub.chat(&id, Turn::Idle, first_turn(user_prompt("Hello."), [text("hi", "Hi.")]));
    let workspace = hub.workspace_record(&id);
    let mut preferences = Preferences::in_memory();
    preferences.left_on(Some(&paired().hub_key), Some(&workspace.id));
    let reachable = Arc::new(AtomicBool::new(false));
    let mut phone = Phone::open_on_paired_twice(cx, &hub, preferences, reachable.clone());
    phone.tap("hubs");
    phone.choose(&den().hub_name);
    phone.wait("the other hub", |phone| phone.is_connected());
    reachable.store(true, Ordering::Relaxed);
    phone.wait("the first hub's workspaces in the background", |phone| phone.workspaces_loaded_on(&paired().hub_key));
    assert_eq!(phone.chat_title(), None, "the one shown stays as it was");

    phone.tap("hubs");
    phone.choose(&paired().hub_name);

    assert_eq!(phone.chat_title().as_deref(), Some(workspace.label()));
}

#[test]
fn an_offline_recording_reaches_its_paired_hub_once_even_if_the_phone_loses_the_receipts() {
    use client_core::Hub;
    use client_telemetry::Delivery;
    use protocol::client::telemetry::Signal;
    use telemetry_sdk::client::{Service, testing};

    let mut daemon = TestDaemon::new();
    let vault = paired_vault(&daemon);
    let key = vault.key().unwrap();
    let paired = vault.load().shown().unwrap().clone();
    let hub = paired.hub_key.clone();
    let saved = tempfile::tempdir().unwrap();
    let offline = Delivery::new(Service::IOS, vec![hub.clone()]);
    offline.start(saved.path().into());
    offline.enqueue(&[&hub], Signal::Logs, testing::logs("dictation.progress", "audio_ms"));
    offline.enqueue(
        &[&hub],
        Signal::Metrics,
        testing::metrics("dictation.audio.received", "dictation.inference.duration"),
    );
    offline.enqueue(&[&hub], Signal::Traces, testing::traces("recognition.live", false));
    offline.flush();
    drop(offline);
    assert_eq!(pending(saved.path()), 3);

    // Relaunch twice from the same durable queue, as if the first launch
    // ended after the commits and before the phone could save the receipts.
    for _ in 0..2 {
        let phone = tempfile::tempdir().unwrap();
        let queue = "delivery-v1.sqlite";
        std::fs::copy(saved.path().join(queue), phone.path().join(queue)).unwrap();
        let connection =
            client_dial::connect(daemon.runtime(), &paired, &key, client_endpoint::Route::Any, "roundhouse-ios")
                .unwrap();
        let sender = Delivery::new(Service::IOS, vec![hub.clone()]);
        sender.start(phone.path().into());
        sender.attach(hub.clone(), Hub::caught_up_on(&connection));
        waiting::thread::until(TIMEOUT, "all three receipts", || pending(phone.path()) == 0);
        sender.flush();
    }

    daemon.stop_hub();
    let db = duckdb::Connection::open(daemon.telemetry_path()).unwrap();
    for (table, count) in [("client_logs", 1), ("client_spans", 1), ("client_metrics", 2), ("client_batches", 3)] {
        let query = format!("SELECT count(*) AS n FROM {table} WHERE device=?");
        assert_eq!(db.query_row(&query, [key.public()], |row| row.get::<_, i64>("n")).unwrap(), count, "{table}");
    }
}

#[expect(clippy::disallowed_methods, reason = "The test reads a named column in the phone's private queue")]
fn pending(dir: &Path) -> i64 {
    let db = rusqlite::Connection::open(dir.join("delivery-v1.sqlite")).unwrap();
    db.query_row("SELECT count(*) AS n FROM pending", [], |row| row.get("n")).unwrap()
}
