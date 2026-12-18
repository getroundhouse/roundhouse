//! Each hub is a stand-in, since whether the app stops, restarts or keeps one shows only on a process.

#![cfg(test)]

use desktop::app::{Agents, BuildLine, Linking, Quitting, StoppedHub, Updating};
use desktop::menu_bar::{Choice, Entry};
use gpui_kit::TestAppContext;
use test_hub::{HubBuild, TestHub};

use crate::support::{StandInHub, TestDaemon, Ui, install_a_service};

#[gpui_kit::test]
fn a_hub_across_a_real_break_is_explained_and_can_be_restarted(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let other = daemon.start_stand_in_hub(&["--running", "2"]);
    let mut ui = Ui::open_without_waiting(cx, &daemon);

    ui.wait(
        "the app to see the hub",
        |ui| matches!(ui.view().linking(), Linking::AcrossABreak(status) if status.running_sessions == 2),
    );
    ui.click("restart-hub");

    ui.wait("a new hub", |ui| matches!(ui.view().linking(), Linking::Ready));
    let status = daemon.client().hub_status().unwrap();
    assert_ne!(status.pid, other.0.id());
    assert!(status.on_demand);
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
    let args = ["--speaks-this-protocol", "--build", "1", "--running", "2", "--keeps-workers"];
    let mut older = daemon.start_stand_in_hub(&args);

    let mut ui = Ui::open(cx, &daemon);

    wait_for_the_apps_own_hub(&mut ui, &mut older);
    assert!(older.restarted(), "asked to restart, rather than to stop");
}

#[gpui_kit::test]
fn an_older_hub_that_keeps_its_workers_restarts_once_its_setup_script_is_done(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let args = ["--speaks-this-protocol", "--build", "1", "--running", "2", "--keeps-workers", "--setups", "1"];
    let mut older = daemon.start_stand_in_hub(&args);
    let mut ui = Ui::open(cx, &daemon);
    ui.wait_out_a_look();
    assert!(older.0.try_wait().unwrap().is_none());
    assert!(matches!(ui.build_line().update, Some(Updating::Finishing { .. })));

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
    let args = ["--speaks-this-protocol", "--build", "1", "--keeps-workers", "--setups", "1", ends];
    let mut older = daemon.start_stand_in_hub(&args);

    let mut ui = Ui::open_without_waiting(cx, &daemon);

    wait_for_the_apps_own_hub(&mut ui, &mut older);
    ui.wait("the app to connect", |ui| matches!(ui.view().linking(), Linking::Ready));
    assert!(older.restarted(), "asked to restart, rather than to stop");
}

/// It finishes even with the window in front, since waiting for someone to leave had the update look stuck.
#[gpui_kit::test]
fn an_older_hub_with_an_agent_running_is_kept_and_the_update_finishes_once_it_is_done(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let mut older = daemon.start_stand_in_hub(&["--speaks-this-protocol", "--build", "1", "--running", "1"]);
    let mut ui = Ui::open(cx, &daemon);
    ui.wait_out_a_look();
    assert!(older.0.try_wait().unwrap().is_none(), "running: the older hub is kept, after the app looks again");
    assert!(matches!(ui.build_line().update, Some(Updating::Finishing { .. })), "running: the update waits to finish");
    ui.bring_to_front();

    older.set_running(0);

    wait_for_the_apps_own_hub(&mut ui, &mut older);
    assert!(daemon.client().hub_status().unwrap().on_demand, "the app started this one because it needed it");
}

/// The records don't show a request ending, such as one creating a workspace, so the app looks every so often.
#[gpui_kit::test]
fn an_update_finishes_by_itself_once_nothing_else_is_under_way_on_the_older_hub(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let mut older = daemon.start_stand_in_hub(&["--speaks-this-protocol", "--build", "1", "--requests", "1"]);
    let mut ui = Ui::open(cx, &daemon);
    ui.bring_to_front();
    assert!(matches!(
        ui.build_line().update,
        Some(Updating::Finishing { agents: Agents { working: 0, waiting_on_you: 0 }, .. })
    ));

    older.set_requests(0);
    ui.wait_out_a_look();

    wait_for_the_apps_own_hub(&mut ui, &mut older);
}

#[gpui_kit::test]
fn an_update_finishes_on_the_look_after_one_that_was_under_way_as_the_hub_went_idle(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let mut older = daemon.start_stand_in_hub(&["--speaks-this-protocol", "--build", "1", "--requests", "1"]);
    let mut ui = Ui::open(cx, &daemon);
    ui.bring_to_front();
    older.hold_status();
    ui.wait_out_a_look();
    ui.wait("a look, under way", |_| older.holding_status());

    older.set_requests(0);
    ui.wait_out_a_look();
    older.answer_status();

    wait_for_the_apps_own_hub(&mut ui, &mut older);
}

/// A prompt sent between the app seeing the hub idle and stopping it starts an agent, which mustn't be stopped.
#[gpui_kit::test]
fn an_older_hub_that_is_busy_once_asked_to_stop_is_kept(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let args = ["--speaks-this-protocol", "--build", "1", "--running", "1", "--asked-to-stop-if-idle", "busy"];
    let mut older = daemon.start_stand_in_hub(&args);
    let mut ui = Ui::open(cx, &daemon);

    older.set_running(0);

    let paths = daemon.hub.paths.clone();
    ui.wait("the app to be back on the older hub after it refused", |ui| {
        let refused = local_hub::admin(&paths).is_ok_and(|hub| hub.status().unwrap().running_sessions == 1);
        refused && matches!(ui.view().linking(), Linking::Ready)
    });
    assert!(older.0.try_wait().unwrap().is_none());
    assert!(matches!(ui.build_line().update, Some(Updating::Finishing { .. })));
}

pub(crate) fn on_its_own_build(line: &BuildLine) -> bool {
    line.other_hub.is_none() && line.update.is_none()
}

/// The older hub going, and then the app on its own hub, apart, so a test that times out says which never came.
pub(crate) fn wait_for_the_apps_own_hub(ui: &mut Ui<'_>, older: &mut StandInHub) {
    ui.wait("the older hub to go", |_| older.0.try_wait().unwrap().is_some());
    // The build line also shows only the app's build while it connects.
    ui.wait("the app's own hub", |ui| {
        matches!(ui.view().linking(), Linking::Ready) && on_its_own_build(&ui.build_line())
    });
}

#[gpui_kit::test]
fn an_older_hub_started_by_hand_is_not_offered_to_finish(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build_info(HubBuild::older("0.9.0", test_hub::BUILD_NUMBER - 1, false)).build();

    let mut ui = Ui::open_on(cx, &hub);

    ui.wait("the build line to name the older hub", |ui| ui.build_line().other_hub.is_some());
    assert!(!ui.has("finish-update"));
}
#[gpui_kit::test]
fn a_hub_started_by_hand_is_explained_and_left_alone(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let mut other = daemon.start_stand_in_hub(&["--not-on-demand"]);
    let mut ui = Ui::open_without_waiting(cx, &daemon);

    ui.wait("the app to see the hub", |ui| matches!(ui.view().linking(), Linking::AcrossABreak(_)));

    assert!(!ui.has("restart-hub"));
    assert!(other.0.try_wait().unwrap().is_none());
    local_hub::stop_hub(&daemon.hub.paths).unwrap();
    ui.click("try-hub-again");
    ui.wait("a new hub", |ui| matches!(ui.view().linking(), Linking::Ready));
}

#[gpui_kit::test]
fn the_item_s_quit_leaves_a_hub_started_by_hand_alone(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let mut other = daemon.start_stand_in_hub(&["--not-on-demand"]);
    let mut ui = Ui::open_without_waiting(cx, &daemon);
    ui.wait("the app to see the hub", |ui| matches!(ui.view().linking(), Linking::AcrossABreak(_)));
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
    let mut hub = crate::support::hub_source(dir.path(), test_hub::BUILD, test_hub::BUILD_NUMBER);
    let definition = install_a_service(&hub.paths, &dir.path().join(crate::support::SERVICE));
    let daemon = hub.daemon_mut().unwrap();
    *daemon = daemon.clone().with_service_defined_at(definition);
    let paths = hub.paths.clone();

    let mut ui = Ui::open_window(cx, hub, None);

    ui.wait("the app to see the service stopped", |ui| {
        matches!(ui.view().linking(), Linking::Stopped(StoppedHub::Service(_)))
    });
    assert!(ui.shows_label("start-hub", "Start the hub"));
    assert!(local_hub::connect_local(&paths, "test").is_err(), "no hub is running");
}

#[gpui_kit::test]
fn a_service_stopped_under_an_open_workspace_keeps_it_under_the_strip(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    let service = daemon.look_for_a_service();
    let mut ui = Ui::open_with_a_repository(cx, &daemon);
    ui.new_workspace();

    install_a_service(&daemon.hub.paths, &service);
    local_hub::stop_hub(&daemon.hub.paths).unwrap();

    ui.wait("the app to see the service stopped", |ui| {
        matches!(ui.view().linking(), Linking::Stopped(StoppedHub::Service(_)))
    });
    assert!(ui.has("workspace-title") && ui.has("start-hub-strip") && !ui.has("start-hub"));
    assert!(local_hub::connect_local(&daemon.hub.paths, "test").is_err(), "no hub is running");
}

#[gpui_kit::test]
fn a_hub_newer_than_the_app_is_not_offered_for_restart(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let _newer = daemon.start_stand_in_hub(&["--newer"]);
    let mut ui = Ui::open_without_waiting(cx, &daemon);

    ui.wait("the app to see the hub", |ui| matches!(ui.view().linking(), Linking::AcrossABreak(_)));

    assert!(!ui.has("restart-hub"));
    assert!(ui.has("try-hub-again"));
}

#[gpui_kit::test]
fn restarting_a_hub_that_has_already_gone_still_connects(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let _other = daemon.start_stand_in_hub(&[]);
    let mut ui = Ui::open_without_waiting(cx, &daemon);
    ui.wait("the app to see the hub", |ui| matches!(ui.view().linking(), Linking::AcrossABreak(_)));
    local_hub::stop_hub(&daemon.hub.paths).unwrap();

    ui.click("restart-hub");

    ui.wait("a new hub", |ui| matches!(ui.view().linking(), Linking::Ready));
}

#[gpui_kit::test]
fn a_hub_that_found_an_update_offers_it_and_says_why_it_refused(cx: &mut TestAppContext) {
    use protocol::model::{HubUpdate, Rev};

    let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
    hub.wire().omit_update_records();
    let offer = |version| {
        hub.observe(protocol::fixtures::observed::release_offered(Some(version)));
        hub.set_hub_update(HubUpdate { looked_at_ms: 1, problem: None, attempt: None, rev: Rev::default() });
    };
    offer("1.2.3");
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.wait("the card to offer the hub's update", |ui| ui.has("update-hub"));
    assert!(ui.view().records().hub_update().is_none());

    ui.click("update-hub");

    ui.wait(
        "the card to say why",
        |ui| matches!(ui.build_line().update, Some(Updating::Hub { problem: Some(why), .. }) if !why.is_empty()),
    );
    assert_eq!(hub.asked().last("hub_update_to").unwrap()["version"], "1.2.3");
    assert!(ui.has("update-hub"), "to try again");

    ui.cx.update(desktop::menu_bar::keep_running_without_an_item);
    ui.cx.update(|cx| desktop::menu_bar::use_the_item(None, cx));
    ui.wait("the menu to offer the same update", |ui| {
        let shown = ui.cx.update(|cx| desktop::menu_bar::shown(cx));
        shown.contains(&Entry::Does(Choice::Update, "Update Hub to 1.2.3".into()))
    });
    offer("1.2.4");
    ui.wait("the new offer without the old refusal", |ui| {
        matches!(ui.build_line().update, Some(Updating::Hub { target, updating: false, problem: None, .. }) if target.version == "1.2.4")
    });
    ui.cx.update(|cx| desktop::menu_bar::use_the_item(Some(Choice::Update), cx));
    assert!(matches!(ui.build_line().update, Some(Updating::Hub { updating: false, .. })));
    assert!(ui.view().records().hub_update().is_none());
    assert_eq!(hub.asked().count("hub_update_to"), 1);
}

#[gpui_kit::test]
fn a_late_refusal_cannot_answer_the_same_update_on_a_new_connection(cx: &mut TestAppContext) {
    use std::sync::atomic::{AtomicBool, Ordering};

    use protocol::client::{ClientRequest, ClientResponse};
    use protocol::model::{HubUpdate, Rev};

    let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
    hub.wire().omit_update_records();
    hub.observe(protocol::fixtures::observed::release_offered(Some("1.2.3")));
    hub.set_hub_update(HubUpdate { looked_at_ms: 1, problem: None, attempt: None, rev: Rev::default() });
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.wait("the update", |ui| ui.has("update-hub"));
    let linked = ui.view().hub().clone();
    let first = linked.round();
    let original = AtomicBool::new(true);
    let held = hub.wire().hold(move |request| {
        matches!(request, ClientRequest::HubUpdateTo(_)) && original.swap(false, Ordering::SeqCst)
    });
    hub.wire().respond(|request| matches!(request, ClientRequest::HubUpdateTo(_)), |_| Ok(ClientResponse::Ok));
    ui.click("update-hub");
    ui.wait("the original request", |_| held.held() == 1);

    let next = hub.connector_with_seven()(&"desktop".into()).unwrap();
    linked.carry_on_to(&next);
    ui.wait("the same offer on the new connection", |ui| {
        matches!(ui.build_line().update, Some(Updating::Hub { target, updating: false, .. }) if target.round != first)
            && ui.has("update-hub")
    });
    ui.click("update-hub");
    ui.wait("both requests", |_| hub.asked().count("hub_update_to") == 2);
    let answered = linked.commands().finished();
    held.let_go();
    ui.wait("both answers", |_| answered.try_recv().is_ok());
    ui.frame();
    assert!(matches!(ui.build_line().update, Some(Updating::Hub { updating: true, problem: None, .. })));
}
