//! Tests of keeping the app in the menu bar, with no item there, since a test's would be in the menu bar of the machine
//! it runs on.

#![cfg(test)]

use std::time::Duration;

use desktop::app::{AppView, HubSource, Linking, Quitting, StoppedHub};
use desktop::last_input::last_input_was;
use desktop::menu_bar::{Choice, Entry};
use gpui_kit::VisualTestContext;
use test_hub::{Asked, HubBuild, TestHub};

use crate::menus::{QUIT, choose};
use crate::support::{ClientDir, TestDaemon, Ui, direct_source, wait_out_setup};

/// A test is a build from a checkout, which doesn't keep running in the menu bar until it's turned on.
fn kept_in_the_menu_bar<'a>(cx: &'a mut gpui_kit::TestAppContext, daemon: &TestDaemon) -> Ui<'a> {
    keep_in_the_menu_bar(&daemon.settings_file());
    let ui = Ui::open_with_a_repository(cx, daemon);
    ui.cx.update(desktop::menu_bar::keep_running_without_an_item);
    ui
}

/// Opens the app, kept in the menu bar, on a hub, for tests that never stop or restart the hub.
fn kept_in_the_menu_bar_on_a_hub(cx: &mut gpui_kit::TestAppContext) -> (TestHub, ClientDir, Ui<'_>) {
    let hub = TestHub::builder().build_info(HubBuild::on_demand()).build();
    hub.project("signals");
    let (dir, source) = direct_source(&hub);
    keep_in_the_menu_bar(&source.paths.data_dir.join("settings.json"));
    let ui = Ui::open_on_source(cx, source);
    ui.cx.update(desktop::menu_bar::keep_running_without_an_item);
    (hub, dir, ui)
}

fn keep_in_the_menu_bar(settings: &std::path::Path) {
    std::fs::write(settings, r#"{"keep_in_menu_bar": true}"#).unwrap();
}

fn use_the_item(ui: &mut Ui<'_>, choice: Option<Choice>) {
    ui.cx.update(|cx| desktop::menu_bar::use_the_item(choice, cx));
    ui.frame();
}

fn open_the_item(ui: &mut Ui<'_>) {
    use_the_item(ui, None);
    ui.wait("the hub's status", |ui| offers(ui, Choice::Stop));
}

fn offers(ui: &mut Ui<'_>, choice: Choice) -> bool {
    let shown = ui.cx.update(|cx| desktop::menu_bar::shown(cx));
    shown.iter().any(|entry| matches!(entry, Entry::Does(does, _) if *does == choice))
}

fn in_the_menu_bar(ui: &mut Ui<'_>) -> bool {
    ui.cx.update(|cx| desktop::menu_bar::in_the_menu_bar(cx))
}

fn hub_runs(hub: &HubSource) -> bool {
    local_hub::connect_running(hub.runtime(), &hub.paths, "test").is_ok()
}

#[gpui_kit::test]
fn quitting_and_closing_leave_the_app_in_the_menu_bar_until_its_item_quits(cx: &mut gpui_kit::TestAppContext) {
    let (hub, _dir, mut ui) = kept_in_the_menu_bar_on_a_hub(cx);

    choose(&mut ui, QUIT.0, QUIT.1);
    assert!(in_the_menu_bar(&mut ui), "quitting from the menu");
    assert_eq!(ui.view().quitting, Quitting::No);
    use_the_item(&mut ui, Some(Choice::Open));
    assert!(!in_the_menu_bar(&mut ui));
    assert!(!VisualTestContext::from_window(ui.handle, ui.cx).simulate_close(), "the window stays for later");
    ui.frame();
    assert!(in_the_menu_bar(&mut ui), "closing the window");

    open_the_item(&mut ui);
    use_the_item(&mut ui, Some(Choice::Quit));
    ui.wait("the question", |ui| ui.asked().is_some());
    let (title, detail) = ui.asked().unwrap();
    assert_eq!(title, "Quit Roundhouse?");
    if cfg!(target_os = "macos") {
        assert_eq!(detail, "This Mac’s hub will keep running in the background after you quit.");
    } else {
        assert!(detail.ends_with("'s hub keeps running unless you stop it too."), "{detail}");
    }
    assert!(!in_the_menu_bar(&mut ui), "it asks over the window");
    ui.click("quit-act");
    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert!(hub.connect("test").is_ok(), "the hub was left running");
}

/// What the app last told the hub of whether someone could be working in it, `None` before it has said.
fn said_in_use(asked: &Asked) -> Option<bool> {
    asked.last("client_in_use")?.get("in_use")?.as_bool()
}

/// A hub that updates itself waits for every app connected to it to say it isn't in use.
#[gpui_kit::test]
fn the_app_tells_the_hub_it_isnt_in_use_while_in_the_menu_bar_or_once_the_computer_is_left_half_an_hour(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (hub, _dir, mut ui) = kept_in_the_menu_bar_on_a_hub(cx);
    let asked = hub.asked();
    let a_minute = Duration::from_mins(1);
    ui.cx.update(|cx| last_input_was(Some(Duration::from_secs(1)), cx));

    choose(&mut ui, QUIT.0, QUIT.1);
    ui.wait("the hub to hear the app went to the menu bar", |_| said_in_use(&asked) == Some(false));
    use_the_item(&mut ui, Some(Choice::Open));
    ui.wait("the hub to hear the app came back", |_| said_in_use(&asked) == Some(true));

    ui.cx.update(|cx| last_input_was(Some(Duration::from_mins(31)), cx));
    ui.cx.executor().advance_clock(a_minute);
    ui.wait("the hub to hear nobody has used the computer for half an hour", |_| said_in_use(&asked) == Some(false));
    ui.cx.update(|cx| last_input_was(Some(Duration::from_secs(1)), cx));
    ui.cx.executor().advance_clock(a_minute);
    ui.wait("the hub to hear someone is back", |_| said_in_use(&asked) == Some(true));
}

/// A run to try a change goes once its window is closed.
#[gpui_kit::test]
fn a_build_from_a_checkout_quits_as_its_window_closes_until_the_setting_is_on(cx: &mut gpui_kit::TestAppContext) {
    let hub = TestHub::new();
    hub.project("signals");
    let mut ui = Ui::open_on(cx, &hub);
    ui.cx.update(desktop::menu_bar::keep_running_without_an_item);

    assert!(VisualTestContext::from_window(ui.handle, ui.cx).simulate_close(), "the window stayed");
    assert!(!in_the_menu_bar(&mut ui));
}

#[gpui_kit::test]
fn the_item_s_quit_can_stop_the_app_s_hub_too(cx: &mut gpui_kit::TestAppContext) {
    let daemon = TestDaemon::new();
    let mut ui = kept_in_the_menu_bar(cx, &daemon);

    open_the_item(&mut ui);
    use_the_item(&mut ui, Some(Choice::Quit));
    ui.wait("the question", |ui| ui.asked().is_some());
    let deadline = ui.cx.read(desktop::shutdown_deadline).expect("deadline set before Stop Hub and Quit");
    ui.click("quit-stop-hub");
    if cfg!(target_os = "macos") {
        assert_eq!(ui.label("quit-act").as_deref(), Some("Stop Hub and Quit"));
        assert!(hub_runs(&daemon.hub), "checking alone doesn't stop the hub");
        ui.click("quit-act");
    }
    assert_eq!(
        ui.cx.read(desktop::shutdown_deadline),
        Some(deadline),
        "Stop Hub and Quit cleared the shutdown deadline"
    );

    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert_eq!(ui.cx.read(desktop::shutdown_deadline), Some(deadline), "finishing Stop Hub and Quit lost the deadline");
    assert!(!hub_runs(&daemon.hub), "the hub is still running");
}

/// Quitting doesn't wait on the hub, so a hub that doesn't answer can't keep the app from quitting.
#[gpui_kit::test]
fn the_item_s_quit_waits_on_nothing_the_menu_didn_t_read(cx: &mut gpui_kit::TestAppContext) {
    let (hub, _dir, mut ui) = kept_in_the_menu_bar_on_a_hub(cx);

    use_the_item(&mut ui, Some(Choice::Quit));

    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert!(ui.asked().is_none());
    assert!(hub.connect("test").is_ok());
}

/// Such as one the command line started.
#[gpui_kit::test]
fn a_hub_started_while_the_app_s_is_stopped_is_connected_to(cx: &mut gpui_kit::TestAppContext) {
    let daemon = TestDaemon::new();
    let mut ui = kept_in_the_menu_bar(cx, &daemon);
    use_the_item(&mut ui, Some(Choice::Stop));
    ui.wait("the hub to stop", |ui| matches!(ui.view().linking(), Linking::Stopped(StoppedHub::Own)));

    drop(daemon.client());
    let view = ui.view.clone();
    ui.cx.update(|cx| view.update(cx, AppView::connect));

    ui.wait("the app to connect", |ui| matches!(ui.view().linking(), Linking::Ready));
}

#[gpui_kit::test]
fn stopping_the_app_s_hub_from_the_item_keeps_it_stopped_until_it_s_started(cx: &mut gpui_kit::TestAppContext) {
    let daemon = TestDaemon::new();
    let mut ui = kept_in_the_menu_bar(cx, &daemon);
    open_the_item(&mut ui);
    assert!(offers(&mut ui, Choice::Restart));

    use_the_item(&mut ui, Some(Choice::Stop));

    ui.wait("the hub to stop", |ui| matches!(ui.view().linking(), Linking::Stopped(StoppedHub::Own)));
    assert!(!hub_runs(&daemon.hub), "the app started another hub");
    use_the_item(&mut ui, None);
    assert!(offers(&mut ui, Choice::Start));
    use_the_item(&mut ui, Some(Choice::Start));
    ui.wait("the hub to start again", |ui| matches!(ui.view().linking(), Linking::Ready));
    assert!(hub_runs(&daemon.hub));
}

#[gpui_kit::test]
fn a_stopped_hub_offers_start_with_the_sidebar_open_or_closed(cx: &mut gpui_kit::TestAppContext) {
    let daemon = TestDaemon::new();
    let mut ui = kept_in_the_menu_bar(cx, &daemon);
    ui.new_workspace();
    // Stop asks first while the setup script runs, and this is about stopping, not the question.
    wait_out_setup(&mut ui);

    use_the_item(&mut ui, Some(Choice::Stop));

    ui.wait("the hub to stop", |ui| matches!(ui.view().linking(), Linking::Stopped(StoppedHub::Own)));
    assert!(ui.has("workspace-title"), "the workspace stays open");
    assert!(!ui.has("start-hub"), "the pane that takes the workspace's place");
    let switcher = ui.labels_in("hub-switcher");
    assert!(
        switcher.iter().any(|label| label.starts_with("Switch hub: ") && label.ends_with(", Stopped")),
        "{switcher:?}"
    );
    ui.click("toggle-sidebar");
    assert!(ui.label("compact-hub").unwrap().ends_with(" · Stopped"));
    assert_eq!(ui.bounds("compact-hub").left(), ui.bounds("toggle-sidebar").right() + gpui_kit::px(4.0));
    assert_eq!(ui.bounds("workspace-title").left(), ui.bounds("compact-hub").right() + gpui_kit::px(16.0));
    ui.pick_item("compact-hub", "Start the hub");
    ui.wait("the hub to start again", |ui| matches!(ui.view().linking(), Linking::Ready));
    assert!(!ui.has("compact-hub"));
    ui.click("toggle-sidebar");
    wait_out_setup(&mut ui);

    use_the_item(&mut ui, Some(Choice::Stop));
    ui.wait("the hub to stop again", |ui| matches!(ui.view().linking(), Linking::Stopped(StoppedHub::Own)));
    ui.click("hub-switcher");
    ui.click_menu_item("Start the hub");
    ui.wait("the hub to start from the switcher", |ui| matches!(ui.view().linking(), Linking::Ready));
    assert!(hub_runs(&daemon.hub));
}

#[gpui_kit::test]
fn restarting_the_app_s_hub_from_the_item_connects_to_the_next(cx: &mut gpui_kit::TestAppContext) {
    let daemon = TestDaemon::new();
    let mut ui = kept_in_the_menu_bar(cx, &daemon);
    let pid = |daemon: &TestDaemon| {
        local_hub::connect_running(daemon.runtime(), &daemon.hub.paths, "test")
            .and_then(|hub| hub.hub_status())
            .map(|s| s.pid)
    };
    let before = pid(&daemon).unwrap();

    use_the_item(&mut ui, Some(Choice::Restart));

    ui.wait("the next hub", |ui| {
        matches!(ui.view().linking(), Linking::Ready) && pid(&daemon).is_ok_and(|now| now != before)
    });
}

#[gpui_kit::test]
fn stopping_the_app_s_hub_asks_first_while_agents_are_at_work(cx: &mut gpui_kit::TestAppContext) {
    let daemon = TestDaemon::new();
    let mut hub = daemon.start_stand_in_hub(&["--speaks-this-protocol", "--running", "2"]);
    keep_in_the_menu_bar(&daemon.settings_file());
    let mut ui = Ui::open(cx, &daemon);
    ui.cx.update(desktop::menu_bar::keep_running_without_an_item);
    ui.wait("the hub", |ui| matches!(ui.view().linking(), Linking::Ready));

    use_the_item(&mut ui, Some(Choice::Stop));

    ui.wait("the question", |ui| ui.asked().is_some());
    let (title, detail) = ui.asked().unwrap();
    assert_eq!(title, "Stop the hub?");
    assert!(detail.starts_with("This stops the 2 agents running on it."), "{detail}");
    assert!(hub.0.try_wait().unwrap().is_none(), "it stopped before it was answered");
    ui.click("stop-hub-act");
    ui.wait("the hub to stop", |ui| matches!(ui.view().linking(), Linking::Stopped(StoppedHub::Own)));
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn quitting_from_the_item_checks_background_activity_even_while_hidden(cx: &mut gpui_kit::TestAppContext) {
    use desktop::{Permission, Standing};

    let (hub, _dir, mut ui) = kept_in_the_menu_bar_on_a_hub(cx);
    choose(&mut ui, QUIT.0, QUIT.1);
    assert!(in_the_menu_bar(&mut ui));
    assert!(ui.asked().is_none());
    ui.cx.update(|cx| desktop::set_permission(Permission::Background, Standing::Off, cx));
    open_the_item(&mut ui);
    use_the_item(&mut ui, Some(Choice::Quit));
    ui.wait("the warning", |ui| ui.has("login-items"));
    assert!(ui.asked().unwrap().1.contains("may stop agents"));
    ui.click("quit-stop-hub");
    assert!(!ui.has("login-items"));
    assert_eq!(ui.label("quit-act").as_deref(), Some("Stop Hub and Quit"));
    ui.press("enter");
    assert_eq!(ui.view().quitting, Quitting::No);
    use_the_item(&mut ui, Some(Choice::Quit));
    ui.wait("the warning with the box unchecked again", |ui| ui.has("login-items"));
    ui.click("login-items");
    assert_eq!(ui.cx.read(desktop::permissions_opened), [Permission::Background]);
    assert_eq!(ui.view().quitting, Quitting::No);
    assert!(ui.cx.read(desktop::shutdown_deadline).is_none());
    ui.cx.update(|cx| desktop::set_permission(Permission::Background, Standing::Allowed, cx));
    open_the_item(&mut ui);
    use_the_item(&mut ui, Some(Choice::Quit));
    ui.wait("the usual question", |ui| ui.has("quit-act"));
    assert!(!ui.has("login-items"));
    ui.press("enter");
    ui.wait("the app to quit", |ui| ui.view().quitting == Quitting::Quit);
    assert!(hub.connect("test").is_ok());
}
