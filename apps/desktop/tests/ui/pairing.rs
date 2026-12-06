#![cfg(test)]

use gpui_kit::{AppContext as _, TestAppContext};
use protocol::model::{AgentKind, WorkspaceId};
use protocol::pairing::{PairingCode, PairingLink};

use crate::support::{Stack, Ui, hub_environment, open_menu_item, sidebar_row};

const PAIR: &str =
    if cfg!(target_os = "macos") { "Pair a device with this Mac…" } else { "Pair a device with this computer…" };
const CONNECT: &str = "Connect another hub…";
const THIS: &str = if cfg!(target_os = "macos") { "This Mac" } else { "This computer" };

#[spec_link::spec(
    "sidebar/hub-switcher.md",
    "pair-a-device-with-this-mac-makes-a-link-that-another-device-pairs-with-to-reach-this-mac-s-hub"
)]
#[gpui_kit::test]
fn pairing_a_device_copies_its_link_and_confirms_when_the_device_connects(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let _hub = stack.start_hub_ahead(&hub_environment());
    let mut ui = Ui::open(cx, &stack);

    ui.click("hub-switcher");
    ui.click_menu_item(PAIR);
    ui.wait("the pairing link", |ui| ui.has("copy-pairing-link"));

    ui.click("copy-pairing-link");
    let copied = ui.cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text())).unwrap();
    assert_eq!(ui.label("copy-pairing-link").as_deref(), Some("Copied"));
    let link = PairingLink::parse(&copied).unwrap();

    let claimed = std::thread::spawn(move || {
        let key = client_endpoint::ClientKey::make();
        client_dial::pair(&link, &key, client_endpoint::Route::Any, "Ada’s iPhone").unwrap()
    });
    ui.wait("the dialog to confirm the paired device", |ui| ui.has("paired-device-card") && ui.has("done-share-hub"));
    assert!(ui.shows_label("share-hub-dialog", "Ada’s iPhone, Connected"));
    claimed.join().unwrap();

    ui.click("done-share-hub");
    assert!(!ui.has_dialog());
}

#[spec_link::spec(
    "sidebar/hub-switcher.md",
    "the-hub-switcher-above-home-names-the-hub-the-window-shows-and-its-menu-chooses-another"
)]
#[spec_link::spec(
    "sidebar/hub-switcher.md",
    "the-switcher-says-how-a-hub-stands-so-a-hub-that-isn-t-showing-can-still-be-followed"
)]
#[spec_link::spec(
    "sidebar/hub-switcher.md",
    "connect-another-hub-adds-a-hub-from-the-pairing-link-made-on-its-machine"
)]
#[spec_link::spec("sidebar/hub-switcher.md", "when-connecting-fails-the-dialog-says-why-and-stays-open")]
#[spec_link::spec("sidebar/hub-switcher.md", "once-paired-the-hub-is-saved-and-the-window-shows-it")]
#[spec_link::spec("sidebar/hub-switcher.md", "a-hub-that-can-t-be-reached-stays-showing")]
#[spec_link::spec(
    "sidebar/hub-switcher.md",
    "pair-a-device-with-this-mac-makes-a-link-that-another-device-pairs-with-to-reach-this-mac-s-hub"
)]
#[spec_link::spec(
    "sidebar/add-project.md",
    "add-project-at-the-right-end-of-the-sidebar-s-heading-opens-the-same-dialog-on-every-hub"
)]
#[spec_link::spec("sidebar/add-project.md", "on-this-mac-s-hub-choose-a-folder-adds-a-checkout-on-this-mac")]
#[gpui_kit::test]
fn connecting_another_hub_previews_it_keeps_errors_inline_and_switches_with_this_computers_name(
    cx: &mut TestAppContext,
) {
    let local = Stack::new();
    let _local_hub = local.start_hub_ahead(&hub_environment());
    let local_repo = local.client().repo_add(local.repo().to_str().unwrap()).unwrap();
    let local_ws = local.client().workspace_create(&local_repo.id, None, None, None).unwrap();

    let remote = Stack::new();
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
    ui.input(&wrong_code.to_string());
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
    assert!(ui.view().error.is_none(), "connection failures stay inside the dialog");

    // Because the rejected code selected the input, pasting the live link replaces it straight away.
    ui.input(&pairing.link.to_string());
    ui.press("enter");
    ui.wait("the app to switch to the remote hub", |ui| !ui.has_dialog() && ui.has("first-add-project"));
    adds_a_project_there_by_its_address(&mut ui, &remote, &local);

    // The hub lists every client it admits by its key, the test's own among them, so this looks for the one that paired.
    let devices = remote.client().device_list().unwrap();
    let paired: Vec<_> = devices.iter().filter(|device| device.name == "Ada’s MacBook Air").collect();
    assert_eq!(paired.len(), 1, "{devices:?}");

    let in_the_menu = the_menu_once_a_reply_here_needs_a_look(&mut ui, &local, &local_ws.id, &pairing.link.hub_name);
    assert_eq!(in_the_menu, (1, 1), "this hub, with what needs a look, and the one saved");

    ui.click("hub-switcher");
    ui.click_menu_item(PAIR);
    ui.wait("the local hub's pairing link", |ui| ui.has("copy-pairing-link"));
    ui.click("cancel-share-hub");
    assert!(!ui.has_dialog());

    // The remote hub is still listening, so revoking this computer's credential returns Unauthorized.
    let _still_listening = remote.client().pairing_start().unwrap();
    // This test's client dials with the app's key, so revoking it closes this connection too, which may be before it hears
    // the answer.
    let _ = remote.client().device_revoke(&paired[0].id);
    ui.wait("the revoked screen", |ui| ui.has("pair-hub-again") && ui.has("failed-switch-local"));
    assert!(!ui.has(sidebar_row(&local_ws.id)), "this computer's workspaces show only once chosen");
    ui.click("failed-switch-local");
    ui.wait("back on this computer's hub", |ui| ui.has(sidebar_row(&local_ws.id)));
}

/// What the switcher's menu shows once a reply on this computer's hub needs a look: this hub's row with its count, and
/// the saved hub's row.
fn the_menu_once_a_reply_here_needs_a_look(
    ui: &mut Ui<'_>,
    local: &Stack,
    workspace: &WorkspaceId,
    saved: &str,
) -> (usize, usize) {
    let session = local.client().session_ensure(workspace, AgentKind::Claude).unwrap();
    local.client().session_prompt(&session.id, "say:look here", None).unwrap();
    ui.wait("the background hub's unread count on the switcher", |ui| ui.has("hub-switcher-needs-a-look"));
    ui.click("hub-switcher");
    let in_the_menu = (ui.labelled(&format!("{THIS}, 1")).len(), ui.labelled(saved).len());
    ui.press("escape");
    in_the_menu
}

#[spec_link::spec(
    "sidebar/hub-switcher.md",
    "the-hub-switcher-above-home-names-the-hub-the-window-shows-and-its-menu-chooses-another"
)]
#[spec_link::spec(
    "sidebar/hub-switcher.md",
    "the-switcher-says-how-a-hub-stands-so-a-hub-that-isn-t-showing-can-still-be-followed"
)]
#[spec_link::spec("sidebar/hub-switcher.md", "each-hub-keeps-where-it-was-while-another-shows")]
#[spec_link::spec("sidebar/hub-switcher.md", "a-hub-that-can-t-be-reached-stays-showing")]
#[gpui_kit::test]
fn an_open_workspace_on_a_remote_hub_stays_drawn_when_the_hub_goes_unreachable(cx: &mut TestAppContext) {
    let local = Stack::new();
    let _local_hub = local.start_hub_ahead(&hub_environment());
    let remote = Stack::new();
    let remote_hub = remote.start_hub_ahead(&hub_environment());
    let local_repo = local.client().repo_add(local.repo().to_str().unwrap()).unwrap();
    let local_ws = local.client().workspace_create(&local_repo.id, None, None, None).unwrap();
    let repo = remote.client().repo_add(remote.repo().to_str().unwrap()).unwrap();
    let ws = remote.client().workspace_create(&repo.id, None, None, None).unwrap();
    let pairing = remote.client().pairing_start().unwrap();

    let mut ui = Ui::open(cx, &local);
    ui.click("hub-switcher");
    ui.click_menu_item(CONNECT);
    ui.input(&pairing.link.to_string());
    ui.press("enter");
    ui.wait("the remote workspace row", |ui| !ui.has_dialog() && ui.has(sidebar_row(&ws.id)));

    ui.click(sidebar_row(&ws.id));
    ui.wait("the remote workspace's composer", |ui| ui.has(look::Region::Composer.id()));
    assert!(!ui.has(sidebar_row(&local_ws.id)), "only the hub's own workspaces");
    ui.input("half typed");
    ui.click("hub-switcher");
    ui.click_menu_item(THIS);
    ui.wait("this computer's workspaces", |ui| ui.has(sidebar_row(&local_ws.id)) && !ui.has(sidebar_row(&ws.id)));
    ui.click("hub-switcher");
    ui.click_menu_item(&pairing.link.hub_name);
    ui.wait("the remote hub again", |ui| ui.has(sidebar_row(&ws.id)) && ui.has(look::Region::Composer.id()));
    let shown = ui.texts_shown();
    assert!(shown.contains(": half typed"), "the workspace it showed, with what was typed in it: {shown}");

    drop(remote_hub);
    ui.wait("the switcher to report the hub offline", |ui| {
        ui.shows_label("hub-switcher", &format!("Switch hub: {}, Offline", pairing.link.hub_name))
    });
    assert!(ui.has(look::Region::Composer.id()), "the open workspace stays on screen while unreachable");
}

fn adds_a_project_there_by_its_address(ui: &mut Ui<'_>, remote: &Stack, local: &Stack) {
    ui.click("add-project");
    ui.wait("Add project's dialog", |ui| ui.has("add-project-dialog"));
    assert!(!ui.has("add-project-folder"), "no folder to choose on the other machine");

    ui.click("add-project-address");
    ui.input("https://gitlab.com/ada/elsewhere.git");
    ui.click("add-project-confirm");
    ui.wait("the dialog to close once it's added", |ui| !ui.has_dialog());

    let named =
        |stack: &Stack| stack.client().repo_list().unwrap().into_iter().map(|repo| repo.name).collect::<Vec<_>>();
    assert_eq!(named(remote), ["elsewhere"], "added to the remote hub");
    assert!(!named(local).contains(&"elsewhere".to_owned()), "and not to this machine's");
}

fn pair_is_off(ui: &mut Ui<'_>) -> Option<bool> {
    ui.click("hub-switcher");
    ui.frame();
    let off = ui.cx.update_window(ui.handle, |_, window, _| open_menu_item(window, PAIR).disabled()).unwrap();
    ui.press("escape");
    off
}

#[spec_link::spec(
    "sidebar/hub-switcher.md",
    "pair-a-device-with-this-mac-makes-a-link-that-another-device-pairs-with-to-reach-this-mac-s-hub"
)]
#[gpui_kit::test]
fn pair_a_device_is_greyed_out_while_this_computers_hub_isnt_connected(cx: &mut TestAppContext) {
    let mut stack = Stack::new();
    stack.client().repo_list().unwrap();
    let _daemon = stack.without_a_daemon();
    let mut ui = Ui::open(cx, &stack);
    let connected = pair_is_off(&mut ui);

    ui.lose_the_hub(&stack);

    assert_ne!(connected, Some(true), "on while the hub is connected");
    assert_eq!(pair_is_off(&mut ui), Some(true));
}

/// The dialog counts down on the window's clock, which the test moves, while the hub's links last by the system's.
#[spec_link::spec("sidebar/hub-switcher.md", "a-pairing-link-works-once-for-ten-minutes")]
#[gpui_kit::test]
fn a_pairing_link_expires_after_ten_minutes_and_making_another_leaves_the_earlier_working(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let _hub = stack.start_hub_ahead(&hub_environment());
    let mut ui = Ui::open(cx, &stack);
    ui.click("hub-switcher");
    ui.click_menu_item(PAIR);
    ui.wait("the first link", |ui| ui.has("copy-pairing-link"));
    ui.click("copy-pairing-link");
    let copied = ui.cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text())).unwrap();
    let first = PairingLink::parse(&copied).unwrap();
    ui.click("cancel-share-hub");
    ui.click("hub-switcher");
    ui.click_menu_item(PAIR);
    ui.wait("the second link", |ui| ui.has("copy-pairing-link"));

    ui.cx.executor().advance_clock(std::time::Duration::from_mins(9));
    ui.frame();
    let after_nine_minutes = ui.has("copy-pairing-link");
    ui.cx.executor().advance_clock(std::time::Duration::from_mins(2));
    ui.wait("the link to expire", |ui| ui.has("retry-pairing-link"));

    assert!(after_nine_minutes, "it works for ten minutes");
    assert!(!ui.has("copy-pairing-link"), "an expired link can't be copied");
    let paired = std::thread::spawn(move || {
        let key = client_endpoint::ClientKey::make();
        client_dial::pair(&first, &key, client_endpoint::Route::Any, "Ada’s iPhone")
    });
    assert!(paired.join().unwrap().is_ok(), "the first link still works");
    ui.click("retry-pairing-link");
    ui.wait("a new link", |ui| ui.has("copy-pairing-link"));
}
