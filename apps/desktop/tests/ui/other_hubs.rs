//! Each hub is a stand-in, since whether the app stops, restarts or keeps one shows only on a process.

#![cfg(test)]

use desktop::app::{BuildLine, ConnectionFailure, Linking, Quitting, StoppedHub, Updating};
use desktop::menu_bar::{Choice, Entry};
use gpui_kit::TestAppContext;
use test_hub::{HubBuild, TestHub};

use crate::support::{StandInHub, TestDaemon, Ui, install_a_service};

#[gpui_kit::test]
fn an_incompatible_hub_is_left_running_until_stopped_separately(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let mut other = daemon.start_stand_in_hub(&["--running", "2"]);
    let mut ui = Ui::open_without_waiting(cx, &daemon);

    ui.wait("a version refusal", |ui| {
        matches!(
            ui.view().linking(),
            Linking::Failed(ConnectionFailure::Local(why)) if why.contains("no application protocol in common")
        )
    });
    assert!(!ui.has("restart-hub"));
    assert!(other.0.try_wait().unwrap().is_none());

    drop(other);
    ui.click("try-hub-again");
    ui.wait("a new hub", |ui| matches!(ui.view().linking(), Linking::Ready));
}

#[gpui_kit::test]
fn an_older_hub_with_nothing_running_is_replaced_when_the_app_connects(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let older = daemon.start_stand_in_hub(&["--speaks-this-protocol", "--build", "1"]);

    let _ui = Ui::open(cx, &daemon);

    let status = daemon.client().hub_status().unwrap();
    assert_ne!(status.pid, older.0.id());
    assert!(status.on_demand, "the app started this one because it needed it");
}

/// A restart stops none of its agents, so the app doesn't wait for them.
#[gpui_kit::test]
fn an_older_hub_that_keeps_its_workers_is_restarted_at_once_with_agents_running(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let args = ["--speaks-this-protocol", "--build", "1", "--running", "2"];
    let mut older = daemon.start_stand_in_hub(&args);

    let mut ui = Ui::open(cx, &daemon);

    wait_for_the_apps_own_hub(&mut ui, &mut older);
    assert!(older.restarted(), "asked to restart, rather than to stop");
}

#[gpui_kit::test]
fn an_older_hub_that_keeps_its_workers_restarts_once_its_setup_script_is_done(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let args = ["--speaks-this-protocol", "--build", "1", "--running", "2", "--setups", "1"];
    let mut older = daemon.start_stand_in_hub(&args);
    let mut ui = Ui::open(cx, &daemon);
    assert!(older.0.try_wait().unwrap().is_none());
    assert!(matches!(ui.build_line().update, Some(Updating::Finishing { .. })));

    older.set_running(3);
    older.set_setups(0);

    wait_for_the_apps_own_hub(&mut ui, &mut older);
    assert!(older.restarted(), "asked to restart, rather than to stop");
}

/// A script can end between the app seeing it running and asking for the restart, so the hub goes as the app joins it.
#[gpui_kit::test]
fn an_older_hub_that_goes_as_the_app_joins_it_leaves_the_app_on_its_own_hub(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let ends = "--setups-end-as-it-restarts";
    let args = ["--speaks-this-protocol", "--build", "1", "--setups", "1", ends];
    let mut older = daemon.start_stand_in_hub(&args);

    let mut ui = Ui::open_without_waiting(cx, &daemon);

    wait_for_the_apps_own_hub(&mut ui, &mut older);
    ui.wait("the app to connect", |ui| matches!(ui.view().linking(), Linking::Ready));
    assert!(older.restarted(), "asked to restart, rather than to stop");
}

pub(crate) fn on_its_own_build(line: &BuildLine) -> bool {
    line.update.is_none()
}

/// The older hub going, and then the app on its own hub, apart, so a test that times out says which never came.
pub(crate) fn wait_for_the_apps_own_hub(ui: &mut Ui<'_>, older: &mut StandInHub) {
    ui.wait("the older hub to go", |_| older.0.try_wait().unwrap().is_some());
    ui.wait("the app's own hub", |ui| {
        let line = ui.build_line();
        ui.view().is_connected() && ui.view().hub().hub_version() == line.app && on_its_own_build(&line)
    });
}

#[gpui_kit::test]
fn an_older_hub_started_by_hand_leaves_the_app_version_shortcut_and_offers_no_restart(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build_info(HubBuild::older("0.9.0", test_hub::BUILD_NUMBER - 1, false)).build();

    let mut ui = Ui::open_on(cx, &hub);

    ui.wait("the app to see the older hub", |ui| ui.view().hub().hub_version() == "0.9.0");
    assert!(ui.shows_label("version", test_hub::BUILD));
    assert!(!ui.has("finish-update"));

    ui.click("version");

    ui.wait("Updates in app settings", |ui| ui.has("settings-page-updates") && ui.has("installed-version"));
    assert!(ui.texts_shown().contains(&format!("Version {}", test_hub::BUILD)));
}

#[gpui_kit::test]
fn the_item_s_quit_leaves_a_hub_started_by_hand_alone(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let mut other = daemon.start_stand_in_hub(&["--not-on-demand", "--speaks-this-protocol"]);
    let mut ui = Ui::open_without_waiting(cx, &daemon);
    ui.wait("the app to see the hub", |ui| matches!(ui.view().linking(), Linking::Ready));
    ui.cx.update(desktop::menu_bar::keep_running_without_an_item);
    ui.cx.update(|cx| desktop::menu_bar::use_the_item(None, cx));
    let says_by_hand = |ui: &mut Ui<'_>| {
        let shown = ui.cx.update(|cx| desktop::menu_bar::shown(cx));
        shown.iter().any(|entry| matches!(entry, Entry::Says(text) if text == "Started by hand"))
    };
    ui.wait("the item to have read the hub", says_by_hand);

    ui.cx.update(|cx| desktop::menu_bar::use_the_item(Some(Choice::Quit), cx));

    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert!(!ui.has("quit-stop-hub") && ui.asked().is_none());
    assert!(other.0.try_wait().unwrap().is_none(), "the hub was stopped");
}

#[gpui_kit::test]
fn a_stopped_service_is_offered_to_start_and_no_hub_is_started_in_its_place(cx: &mut TestAppContext) {
    let dir = process::testing::tmp_dir("ahui-service-");
    let runtime = client_dial::ClientRuntime::new("test-client").unwrap();
    let mut hub = crate::support::hub_source(runtime.handle(), dir.path(), test_hub::BUILD, test_hub::BUILD_NUMBER);
    let definition = install_a_service(&hub.paths, &dir.path().join(crate::support::SERVICE));
    let daemon = hub.daemon_mut().unwrap();
    *daemon = daemon.clone().with_service_defined_at(definition);
    let paths = hub.paths.clone();

    let mut ui = Ui::open_window(cx, hub, None);

    ui.wait("the app to see the service stopped", |ui| {
        matches!(ui.view().linking(), Linking::Stopped(StoppedHub::Service(_)))
    });
    assert!(ui.shows_label("start-hub", "Start the hub"));
    assert!(local_hub::connect_local(runtime.handle(), &paths, "test").is_err(), "no hub is running");
}

#[gpui_kit::test]
fn a_stopped_service_leaves_the_workspace_open_with_start_in_the_hub_menu(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    let service = daemon.look_for_a_service();
    let mut ui = Ui::open_with_a_repository(cx, &daemon);
    ui.new_workspace();

    install_a_service(&daemon.hub.paths, &service);
    local_hub::stop_hub(daemon.runtime(), &daemon.hub.paths).unwrap();

    ui.wait("the app to see the service stopped", |ui| {
        matches!(ui.view().linking(), Linking::Stopped(StoppedHub::Service(_)))
    });
    assert!(ui.has("workspace-title") && !ui.has("start-hub"));
    ui.click("hub-switcher");
    assert!(ui.texts_shown().contains("Start the hub"));
    assert!(local_hub::connect_local(daemon.runtime(), &daemon.hub.paths, "test").is_err(), "no hub is running");
}

#[gpui_kit::test]
fn a_hub_newer_than_the_app_is_not_offered_for_restart(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let _newer = daemon.start_stand_in_hub(&["--newer"]);
    let mut ui = Ui::open_without_waiting(cx, &daemon);

    ui.wait("the app to see the hub", |ui| matches!(ui.view().linking(), Linking::Failed(_)));

    assert!(!ui.has("restart-hub"));
    assert!(ui.has("try-hub-again"));
}

#[gpui_kit::test]
fn the_card_and_an_older_menu_choice_start_the_latest_update_on_seven(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
    let offer = |version| hub.offer_hub_update(version);
    offer("1.2.3");
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.wait("the card to offer the hub's update", |ui| ui.has("update-hub"));

    ui.click("update-hub");

    ui.wait(
        "the card to say why",
        |ui| matches!(ui.build_line().update, Some(Updating::Hub { problem: Some(why), .. }) if why.contains("SHA-256")),
    );
    assert!(ui.has("update-hub"), "to try again");

    ui.cx.update(desktop::menu_bar::keep_running_without_an_item);
    ui.cx.update(|cx| desktop::menu_bar::use_the_item(None, cx));
    ui.wait("the menu to offer the same update", |ui| {
        let shown = ui.cx.update(|cx| desktop::menu_bar::shown(cx));
        shown.contains(&Entry::Does(Choice::Update, "Update Hub".into()))
    });
    offer("1.2.4");
    ui.wait("the new offer without the old refusal", |ui| {
        matches!(ui.build_line().update, Some(Updating::Hub { next, updating: false, problem: None, .. }) if next == "1.2.4")
    });
    ui.cx.update(|cx| desktop::menu_bar::use_the_item(Some(Choice::Update), cx));
    ui.wait("the hub to attempt the newer release", |ui| {
        matches!(ui.build_line().update, Some(Updating::Hub { next, problem: Some(why), .. })
            if next == "1.2.4" && why.contains("SHA-256"))
    });
    assert_eq!(hub.asked().count("hub_update_to"), 0);
}

#[gpui_kit::test]
fn a_late_refusal_cannot_answer_the_same_update_on_a_new_connection(cx: &mut TestAppContext) {
    use protocol::client::updates::UpdateOutcome;

    let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
    hub.offer_hub_update("1.2.3");
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.wait("the update", |ui| ui.has("update-hub"));
    let linked = ui.view().hub().clone();
    let requests = linked.watch_requests();
    let held = hub.wire().hold_seven_replies("HubUpdates.update", UpdateOutcome::Unavailable { reason: "old".into() });
    ui.click("update-hub");
    ui.wait("the original request", |_| held.held() == 1);

    let list = hub.wire().held_list.clone();
    list.hold();
    crate::catching_up::connect_again(&mut ui);
    ui.wait("the next list", |_| list.held() > 0);
    list.let_go();
    ui.wait("the same offer on the new connection", |ui| ui.on("update-hub"));
    ui.wait("the old observer to stop", |_| requests.pending().count == 0);
    assert_eq!(held.held(), 1);
    held.let_go();
    ui.wait("the hub to release the late reply", |_| held.held() == 0);
    ui.frame();
    assert!(matches!(ui.build_line().update, Some(Updating::Hub { updating: false, problem: None, .. })));
    ui.click("update-hub");
    ui.wait("an explicit attempt on the new connection", |ui| {
        matches!(ui.build_line().update, Some(Updating::Hub { problem: Some(why), .. }) if why.contains("SHA-256"))
    });
}
