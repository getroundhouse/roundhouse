#![cfg(test)]

use gpui_kit::{AppContext as _, TestAppContext};
use protocol::model::AgentKind;
use protocol::pairing::{PairingCode, PairingLink};

use crate::support::{Stack, Ui, hub_environment, sidebar_row};

const PAIR: &str =
    if cfg!(target_os = "macos") { "Pair a device with this Mac…" } else { "Pair a device with this computer…" };
const CONNECT: &str = "Connect another hub…";

#[spec_link::spec("hubs.md", "you-pair-a-device-with-your-hub-by-opening-a-link-that-works-once")]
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

#[spec_link::spec("hubs.md", "you-pair-a-device-with-your-hub-by-opening-a-link-that-works-once")]
#[spec_link::spec("hubs.md", "pairing-a-device-trusts-it-with-the-hub-s-machine")]
#[spec_link::spec(
    "hubs/connecting.md",
    "when-only-a-person-can-fix-what-stops-the-connection-the-app-says-what-to-do-and-waits-for-them"
)]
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

    // Only devices that paired are listed, and this computer paired by the name the test gave it.
    let devices = remote.client().device_list().unwrap();
    let paired: Vec<_> = devices.iter().filter(|device| device.name == "Ada’s MacBook Air").collect();
    assert_eq!(paired.len(), 1, "{devices:?}");

    let local_session = local.client().session_ensure(&local_ws.id, AgentKind::Claude).unwrap();
    local.client().session_prompt(&local_session.id, "say:look here", None).unwrap();
    ui.wait("the background hub's unread count on the switcher", |ui| ui.has("hub-switcher-needs-a-look"));

    pairs_a_device_with_this_computers_hub(&mut ui, &local);

    // The remote hub is still listening, so revoking this computer's credential returns Unauthorized.
    let _still_listening = remote.client().pairing_start().unwrap();
    // This test's client dials with the app's key, so revoking it closes this connection too, which may be before it hears
    // the answer.
    let _ = remote.client().device_revoke(&paired[0].id);
    ui.wait("the revoked screen", |ui| ui.has("pair-hub-again") && ui.has("failed-switch-local"));
    ui.click("failed-switch-local");
    ui.wait("back on this computer's hub", |ui| ui.has(sidebar_row(&local_ws.id)));
}

#[spec_link::spec("hubs/connecting.md", "an-app-whose-connection-to-its-hub-goes-connects-again-by-itself")]
#[gpui_kit::test]
fn an_open_workspace_on_a_remote_hub_stays_drawn_when_the_hub_goes_unreachable(cx: &mut TestAppContext) {
    let local = Stack::new();
    let _local_hub = local.start_hub_ahead(&hub_environment());
    let remote = Stack::new();
    let remote_hub = remote.start_hub_ahead(&hub_environment());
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

    drop(remote_hub);
    ui.wait("the switcher to report the hub offline", |ui| {
        ui.shows_label("hub-switcher", &format!("Switch hub: {}, Offline", pairing.link.hub_name))
    });
    assert!(ui.has(look::Region::Composer.id()), "the open workspace stays on screen while unreachable");
}

/// Pairing is only on the hub's machine, so with a paired hub selected, the app makes a link to this computer's.
fn pairs_a_device_with_this_computers_hub(ui: &mut Ui<'_>, local: &Stack) {
    ui.click("hub-switcher");
    ui.click_menu_item(PAIR);
    ui.wait("the local hub's pairing link", |ui| ui.has("copy-pairing-link"));
    ui.click("copy-pairing-link");
    let copied = ui.cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text())).unwrap();
    let local_key = local.client().pairing_start().unwrap().link.hub_key;

    assert_eq!(PairingLink::parse(&copied).unwrap().hub_key, local_key, "a link to this computer’s hub");
    ui.click("cancel-share-hub");
    assert!(!ui.has_dialog());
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
