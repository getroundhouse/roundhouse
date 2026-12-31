//! What the app shows while the hub it has reached updates its database before it can answer.

use std::time::Duration;

use client_core::{ClientError, Connection, Introduction, Result};
use desktop::app::{AppView, ConnectionFailure, Linking, StoppedHub};
use gpui_kit::{AppContext as _, TestAppContext};
use local_hub::service::Manager;
use protocol::client::startup::{Startup, StartupFailure};
use test_hub::{TestHub, Turn};

use crate::support::{Ui, direct_source, one_chat, open_on_the_chat};

enum Step {
    Says(Startup),
    CantStart(StartupFailure),
    Serves,
}

/// Connects to a hub that does each step as the test sends it.
fn starting(
    hub: &TestHub,
) -> (flume::Sender<Step>, impl Fn(&Introduction) -> Result<Connection> + Send + Sync + 'static) {
    let (does, steps) = flume::unbounded();
    let dial = hub.connector_with_seven();
    let connect = move |introduction: &Introduction| {
        loop {
            match steps.recv() {
                Ok(Step::Says(step)) => introduction.starting.as_ref().unwrap().hear(&step),
                Ok(Step::CantStart(why)) => return Err(ClientError::DidntStart(why)),
                Ok(Step::Serves) | Err(_) => return dial(introduction),
            }
        }
    };
    (does, connect)
}

fn updated(percent: u8) -> Step {
    Step::Says(Startup::UpdatingDatabase { percent })
}

fn wait_a_while(ui: &mut Ui<'_>, seconds: u64) {
    for _ in 0..seconds {
        ui.cx.executor().advance_clock(Duration::from_secs(1));
    }
}

#[gpui_kit::test]
fn opening_the_app_shows_how_far_the_hub_has_got_for_as_long_as_it_takes(cx: &mut TestAppContext) {
    let (hub, _) = one_chat(Turn::Idle, Vec::new());
    let (does, connect) = starting(&hub);
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_window(cx, source.with_direct(connect), None);
    let shows = |ui: &mut Ui<'_>, stage: &str| ui.shows_label("connection-stage", stage);
    does.send(updated(0)).unwrap();
    ui.wait("the app to hear the update", |ui| ui.cx.read_entity(&ui.view, AppView::hears_hub_start));
    assert!(shows(&mut ui, "Connecting"), "a quick update never shows");

    ui.cx.executor().advance_clock(Duration::from_secs(1));
    assert!(shows(&mut ui, "Updating hub"), "it doesn't say how far until some of it is done");
    does.send(updated(43)).unwrap();
    ui.wait("the update to get further", |ui| shows(ui, "Updating hub · 43%"));
    wait_a_while(&mut ui, 90);
    assert!(shows(&mut ui, "Updating hub · 43%"), "it isn't out of reach");
    let list = hub.wire().held_workspaces.clone();
    list.hold();
    does.send(Step::Serves).unwrap();
    ui.wait("the update to be over", |ui| shows(ui, "Loading workspaces"));
    list.let_go();

    ui.wait("the workspace", |ui| ui.has(look::Region::Composer.id()));
    assert!(!ui.has("connection-stage"));
}

#[gpui_kit::test]
fn an_open_workspace_stays_while_a_hub_that_was_offline_comes_back_updating(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let (does, connect) = starting(&hub);
    let _caught_up = ui.view().connect_directly(connect);
    ui.wait("the connection to go", |ui| ui.label("hub-switcher").unwrap().ends_with(", Reconnecting"));
    wait_a_while(&mut ui, 30);
    assert!(ui.label("hub-switcher").unwrap().ends_with(", Offline"));
    assert!(!ui.has("update-card"));

    does.send(updated(0)).unwrap();
    ui.wait("the hub to be back", |ui| ui.label("hub-switcher").unwrap().ends_with(", Reconnecting"));
    wait_a_while(&mut ui, 90);
    assert!(ui.label("hub-switcher").unwrap().ends_with(", Updating"));
    assert!(ui.has("update-card") && !ui.has("hub-updated"), "none of it is done");
    assert!(ui.has(look::Region::Composer.id()));
    ui.click("toggle-sidebar");
    assert!(ui.label("compact-hub").unwrap().ends_with(" · Updating"));
    does.send(updated(43)).unwrap();
    ui.wait("the update to get further", |ui| ui.label("compact-hub").unwrap().ends_with(" · Updating, 43%"));
    ui.click("toggle-sidebar");
    assert!(ui.has("hub-updated"));
    does.send(Step::Serves).unwrap();

    ui.wait("the hub to serve it", |ui| ui.view().is_connected() && !ui.has("update-card"));
    assert!(!ui.label("hub-switcher").unwrap().contains("Updating"));
}

/// The app looks for the hub between its service stopping and starting again, as it does when it updates itself.
#[gpui_kit::test]
fn a_service_found_stopped_shows_its_update_once_the_next_hub_says_so(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let (does, connect) = starting(&hub);
    let _caught_up = ui.view().connect_directly(connect);
    ui.wait("the connection to go", |ui| ui.label("hub-switcher").unwrap().ends_with(", Reconnecting"));
    let (view, stopped) = (ui.view.clone(), StoppedHub::Service(Manager::Launchd));
    ui.cx.update_entity(&view, |app, cx| app.show_stopped(stopped, cx));
    assert!(ui.label("hub-switcher").unwrap().ends_with(", Stopped"));

    does.send(updated(43)).unwrap();

    ui.wait("the hub to be back", |ui| matches!(ui.view().linking(), Linking::Connecting));
    wait_a_while(&mut ui, 2);
    assert!(ui.label("hub-switcher").unwrap().ends_with(", Updating"));
}

#[gpui_kit::test]
fn a_hub_that_ran_out_of_disk_space_says_so_and_starts_once_asked_again(cx: &mut TestAppContext) {
    let (hub, _) = one_chat(Turn::Idle, Vec::new());
    let (does, connect) = starting(&hub);
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_window(cx, source.with_direct(connect), None);
    does.send(updated(43)).unwrap();
    does.send(Step::CantStart(StartupFailure::DiskFull)).unwrap();
    ui.wait("the failure", |ui| ui.has("try-hub-again"));
    let full = ConnectionFailure::DidntStart(StartupFailure::DiskFull);
    assert!(matches!(ui.view().linking(), Linking::Failed(why) if *why == full));

    does.send(Step::Serves).unwrap();
    ui.click("try-hub-again");

    ui.wait("the workspace", |ui| ui.has(look::Region::Composer.id()));
}
