#![cfg(test)]

use std::time::Duration;

use gpui_kit::{AppContext as _, TestAppContext};
use protocol::client::chats::ChatsClient;
use protocol::client::hub::HubClient;
use protocol::model::{AgentKind, WorkspaceId};
use protocol::pairing::{PairingCode, PairingLink};

use crate::support::{TestDaemon, Ui, hub_environment, project_row, sidebar_row, wait_until};

const PAIR: &str =
    if cfg!(target_os = "macos") { "Pair a device with this Mac…" } else { "Pair a device with this computer…" };
const CONNECT: &str = "Connect another hub…";

#[gpui_kit::test]
fn the_local_hub_hears_the_name_given_to_the_app(cx: &mut TestAppContext) {
    let hub = test_hub::TestHub::new();
    cx.update(|cx| desktop::app::the_device_name_is("  Ada’s MacBook Air\n", cx));

    let _ui = Ui::open_on(cx, &hub);

    let hello = hub.asked().last("hello").unwrap();
    assert_eq!(hello["device"]["name"], "Ada’s MacBook Air");
}

#[gpui_kit::test]
fn pairing_a_device_copies_its_link_and_confirms_when_the_device_connects(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let _hub = daemon.start_hub_ahead(&hub_environment());
    let mut ui = Ui::open(cx, &daemon);

    ui.click("hub-switcher");
    ui.click_menu_item(PAIR);
    wait_until("the pairing link", || ui.has("copy-pairing-link"));

    ui.click("copy-pairing-link");
    let copied = ui.cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text())).unwrap();
    let link = PairingLink::parse(&copied).unwrap();

    let runtime = daemon.runtime().clone();
    let claimed = std::thread::spawn(move || {
        let key = client_endpoint::ClientKey::make();
        client_dial::pair(&runtime, &link, &key, client_endpoint::Route::Any, "Ada’s iPhone").unwrap()
    });
    wait_until("the dialog to confirm the paired device", || ui.has("paired-device-card") && ui.has("done-share-hub"));
    assert!(ui.shows_label("share-hub-dialog", "Ada’s iPhone, Connected"));
    wait_until("the joining client to finish", || claimed.is_finished());
    claimed.join().unwrap();

    ui.click("done-share-hub");
    assert!(!ui.has_dialog());
}

#[gpui_kit::test]
fn connecting_another_hub_previews_it_keeps_errors_inline_and_switches_with_this_computers_name(
    cx: &mut TestAppContext,
) {
    let local = TestDaemon::new();
    let _local_hub = local.start_hub_ahead(&hub_environment());
    let local_repo = test_hub::add_checkout(&local.client(), &local.repo());
    let local_ws = test_hub::create_workspace(&local.client(), &local_repo.id).unwrap();

    let remote = TestDaemon::new();
    let _remote_hub = remote.start_hub_ahead(&hub_environment());
    let mut ui = Ui::open(cx, &local);
    ui.cx.update(|cx| desktop::app::the_device_name_is("Ada’s MacBook Air", cx));

    ui.click("hub-switcher");
    ui.click_menu_item(CONNECT);
    assert!(ui.off("pair-hub"));

    ui.input("not-a-link");
    ui.frame();
    assert!(ui.off("pair-hub"));
    assert!(ui.has("connect-hub-error"));

    let pairing = remote.client().pairing_start().unwrap();
    let mut wrong_code = pairing.link.clone();
    wrong_code.code = PairingCode::from("wrongcode1234567");
    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            window.dispatch_action(Box::new(gpui_kit::component::input::SelectAll), cx);
        })
        .unwrap();
    ui.paste_text(&wrong_code.to_string());
    ui.wait("the previewed computer name", |ui| ui.has("pair-link-device-name"));
    assert_eq!(
        ui.labelled(&format!(
            // The start of its key, as a hub with no relay shows where it is.
            "{}, {}…, Pairs this computer as Ada’s MacBook Air",
            wrong_code.hub_name,
            &wrong_code.hub_key[..16]
        ))
        .len(),
        1
    );
    assert!(ui.on("pair-hub"));

    ui.click("pair-hub");
    ui.wait("the inline rejection", |ui| ui.has("connect-hub-error") && ui.on("pair-hub"));
    assert!(ui.has_dialog());
    assert!(ui.view().latest_error().is_none(), "connection failures stay inside the dialog");

    // Because the rejected code selected the input, pasting the live link replaces it straight away.
    ui.paste_text(&pairing.link.to_string());
    ui.press("enter");
    ui.wait("the app to switch to the remote hub", |ui| !ui.has_dialog() && ui.has("first-add-project"));
    only_github_on_another_machine(&mut ui);

    // The hub lists every client it admits by its key, the test's own among them, so this looks for the one that
    // paired.
    let devices = remote.client().device_list().unwrap();
    let paired: Vec<_> = devices.iter().filter(|device| device.name == "Ada’s MacBook Air").collect();
    assert_eq!(paired.len(), 1, "{devices:?}");

    leave_unread_reply(&local.client(), local_ws.id.clone());
    ui.wait("the background hub's unread count on the switcher", |ui| ui.has("hub-switcher-needs-a-look"));

    ui.click("hub-switcher");
    ui.click_menu_item(PAIR);
    wait_until("the local hub's pairing link", || ui.has("copy-pairing-link"));
    ui.click("cancel-share-hub");
    assert!(!ui.has_dialog());

    // The remote hub is still listening, so revoking this computer's credential returns Unauthorized.
    let _still_listening = remote.client().pairing_start().unwrap();
    // This test's client dials with the app's key, so revoking it closes this connection too, which may be before it
    // hears the answer.
    let _ = remote.client().device_revoke(&paired[0].id);
    ui.wait("the revoked screen", |ui| ui.has("pair-hub-again") && ui.has("failed-switch-local"));
    assert!(ui.has("hub-switcher") && !ui.has("toggle-sidebar"));
    ui.click("failed-switch-local");
    ui.wait("back on this computer's hub", |ui| ui.has(sidebar_row(&local_ws.id)));
}

fn leave_unread_reply(client: &client_core::Connection, workspace: WorkspaceId) {
    let chat = client.send(|api: ChatsClient| api.ensure_open(workspace, AgentKind::Claude)).wait().unwrap().unwrap();
    client.chat_prompt(&chat, "say:look here", None).unwrap();
}

#[gpui_kit::test]
fn switching_hubs_keeps_my_sections_and_its_filter_on_the_paired_hub(cx: &mut TestAppContext) {
    let local = TestDaemon::new();
    let _local_hub = local.start_hub_ahead(&hub_environment());
    let project = test_hub::add_checkout(&local.client(), &local.repo());
    let remote = TestDaemon::new();
    let _remote_hub = remote.start_hub_ahead(&hub_environment());
    let repo = test_hub::add_checkout(&remote.client(), &remote.repo());
    let pairing = remote.client().pairing_start().unwrap();

    let mut ui = Ui::open(cx, &local);
    ui.wait("the local project", |ui| ui.has(project_row(&project.id)));
    ui.pick_item("hub-switcher", CONNECT);
    ui.paste_text(&pairing.link.to_string());
    ui.press("enter");
    ui.wait("the remote project", |ui| !ui.has_dialog() && ui.has(project_row(&repo.id)));
    ui.wait_out_the_dialog_going();
    ui.pick_item("sort-workspaces", "My sections");
    ui.click("filter-projects");
    ui.click(("project-filter-row", 1usize));
    assert!(ui.has("group-Unsorted") && ui.has("clear-project-filter"));

    let modifier = if cfg!(target_os = "macos") { "ctrl" } else { "alt" };
    ui.press(&format!("{modifier}-1"));
    ui.wait("the local project", |ui| ui.has(project_row(&project.id)));
    assert!(!ui.has("group-Unsorted") && !ui.has("clear-project-filter"));
    ui.pick_item("sort-workspaces", "Status");
    ui.press(&format!("{modifier}-2"));
    ui.wait("the remote filter", |ui| ui.has("clear-project-filter"));
    assert!(ui.has("group-Unsorted"));
}

#[gpui_kit::test]
fn an_open_workspace_on_a_remote_hub_stays_drawn_when_the_hub_goes_unreachable(cx: &mut TestAppContext) {
    let local = TestDaemon::new();
    let _local_hub = local.start_hub_ahead(&hub_environment());
    let remote = TestDaemon::new();
    let remote_hub = remote.start_hub_ahead(&hub_environment());
    let repo = test_hub::add_checkout(&remote.client(), &remote.repo());
    let ws = test_hub::create_workspace(&remote.client(), &repo.id).unwrap();
    let pairing = remote.client().pairing_start().unwrap();

    let mut ui = Ui::open(cx, &local);
    ui.click("hub-switcher");
    ui.click_menu_item(CONNECT);
    ui.paste_text(&pairing.link.to_string());
    ui.press("enter");
    ui.wait("the remote workspace row", |ui| !ui.has_dialog() && ui.has(sidebar_row(&ws.id)));

    ui.click(sidebar_row(&ws.id));
    ui.wait("the remote workspace's composer", |ui| ui.has(look::Region::Composer.id()));

    drop(remote_hub);
    ui.wait("the switcher to report the interruption", |ui| {
        ui.shows_label("hub-switcher", &format!("Switch hub: {}, Reconnecting", pairing.link.hub_name))
    });
    assert!(!ui.has("compact-hub"));
    ui.paste_text("Still writing");
    ui.press("enter");
    assert!(ui.off("send"));
    ui.cx.executor().advance_clock(Duration::from_secs(29));
    assert!(ui.label("hub-switcher").unwrap().ends_with(", Reconnecting"));
    ui.cx.executor().advance_clock(Duration::from_secs(1));
    ui.wait("the switcher to report the hub offline", |ui| {
        ui.shows_label("hub-switcher", &format!("Switch hub: {}, Offline", pairing.link.hub_name))
    });
    ui.click("toggle-sidebar");
    let offline = format!("{} · Offline", pairing.link.hub_name);
    assert!(ui.shows_label("compact-hub", &offline));
    ui.pick_item("compact-hub", "Try again now");
    assert!(ui.shows_label("compact-hub", &offline), "a manual retry keeps the warning");
    assert!(ui.has(look::Region::Composer.id()), "the open workspace stays on screen while unreachable");
    ui.press("secondary-a");
    ui.press("secondary-c");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("Still writing"));
}

fn only_github_on_another_machine(ui: &mut Ui<'_>) {
    ui.pick_item("sidebar-add", "Add project");
    ui.wait("Add project's dialog", |ui| ui.has("add-project-dialog"));
    assert!(!ui.has("add-project-folder"));
    assert!(!ui.has("add-project-clones"));
    assert!(!ui.has("add-project-address"));
    ui.click("cancel-add-project");
    ui.wait("the dialog to close", |ui| !ui.has_dialog());
}

#[gpui_kit::test]
fn closing_share_hub_on_client_seven_drops_only_its_watch(cx: &mut TestAppContext) {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let hub = test_hub::TestHub::new();
    hub.pairing().allow();
    let (_dir, source) = crate::support::direct_source(&hub);
    let connect = hub.connector_with_seven();
    let dials = Arc::new(AtomicUsize::new(0));
    let count = dials.clone();
    let mut ui = Ui::open_on_source(
        cx,
        source.with_direct(move |intro| {
            count.fetch_add(1, Ordering::SeqCst);
            connect(intro)
        }),
    );
    let app = ui.view().hub().clone();
    let before = (app.round(), dials.load(Ordering::SeqCst));

    ui.click("hub-switcher");
    ui.click_menu_item(PAIR);
    wait_until("watching the invitation", || ui.has("copy-pairing-link") && hub.hub().pairing_watchers() == 1);
    ui.click("copy-pairing-link");
    let copied = ui.cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text())).unwrap();
    let link = PairingLink::parse(&copied).unwrap();
    let runtime = ui.cx.read(desktop::app_tasks).unwrap().handle().clone();
    assert!(client_dial::block_on(&runtime, app.client::<HubClient>().status().snapshot()).unwrap().is_ok());
    ui.click("cancel-share-hub");
    ui.wait("the pairing watch to close", |ui| !ui.has_dialog() && hub.hub().pairing_watchers() == 0);

    client_dial::block_on(&runtime, hub.hub().pair_device(&link.code, "Phone", "phone")).unwrap().unwrap();
    assert!(client_dial::block_on(&runtime, app.client::<HubClient>().status().snapshot()).unwrap().is_ok());
    assert_eq!((app.round(), dials.load(Ordering::SeqCst)), before);
}
