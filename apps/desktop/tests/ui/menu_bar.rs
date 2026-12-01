//! Keeping the app running in the menu bar: closing the window and quitting leave it there, its item shows this
//! machine's hub, its Quit is the one that quits, asking whether to stop the app's hub too, and its Stop stops that
//! hub without the app starting another. With no item in the menu bar, since a test's would be in the menu bar of the
//! machine it runs on.

#![cfg(test)]

use client_core::HubAdmin;
use client_core::fake_hub::{BUILD, BUILD_NUMBER, HubBuild, World};
use desktop::app::{AppView, HubSource, Linking, Quitting, StoppedHub};
use desktop::menu_bar::{Choice, Entry};
use gpui_kit::VisualTestContext;

use crate::menus::{QUIT, choose};
use crate::support::{FakeHub, Stack, Ui, wait_out_setup};

/// Opens the app on a repository, keeping running in the menu bar, as a release does until it's turned off. A test is
/// a build from a checkout, which doesn't until it's turned on, so it's turned on first.
fn kept_in_the_menu_bar<'a>(cx: &'a mut gpui_kit::TestAppContext, stack: &Stack) -> Ui<'a> {
    keep_in_the_menu_bar(&stack.settings_file());
    let ui = Ui::open_with_a_repository(cx, stack);
    ui.cx.update(desktop::menu_bar::keep_running_without_an_item);
    ui
}

/// [`kept_in_the_menu_bar`] on a fake hub reporting itself as on-demand, for tests that never stop or restart the hub.
fn kept_in_the_menu_bar_on_a_fake_hub(cx: &mut gpui_kit::TestAppContext) -> (FakeHub, Ui<'_>) {
    let mut world = World::default();
    world.repo("signals");
    world.hub = Some(HubBuild { version: BUILD, number: BUILD_NUMBER, on_demand: true });
    let fake = FakeHub::holding(world);
    keep_in_the_menu_bar(&fake.settings_file());
    let ui = Ui::open_on(cx, &fake);
    ui.cx.update(desktop::menu_bar::keep_running_without_an_item);
    (fake, ui)
}

fn keep_in_the_menu_bar(settings: &std::path::Path) {
    std::fs::write(settings, r#"{"keep_in_menu_bar": true}"#).unwrap();
}

fn use_the_item(ui: &mut Ui<'_>, choice: Option<Choice>) {
    ui.cx.update(|cx| desktop::menu_bar::use_the_item(choice, cx));
    ui.frame();
}

/// Opens the item's menu, and waits for it to show the app's hub's status, with Stop.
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
    HubAdmin::connect(&hub.paths.socket).is_ok()
}

/// Quitting from the menu and closing the window send the window to the menu bar and quit nothing, Open Roundhouse
/// brings it back, and the item's Quit quits, asking first whether to leave the app's hub running, which it does.
#[gpui_kit::test]
fn quitting_and_closing_leave_the_app_in_the_menu_bar_until_its_item_quits(cx: &mut gpui_kit::TestAppContext) {
    let (fake, mut ui) = kept_in_the_menu_bar_on_a_fake_hub(cx);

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
    assert!(detail.ends_with("'s hub keeps running unless you stop it too."), "{detail}");
    assert!(!in_the_menu_bar(&mut ui), "it asks over the window");
    ui.click("quit-act");
    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert!(hub_runs(fake.source()), "the hub was left running");
}

/// A build from a checkout, as a test is, quits as its window closes until someone turns the setting on, so one run
/// to try a change goes once it's closed.
#[gpui_kit::test]
fn a_build_from_a_checkout_quits_as_its_window_closes_until_the_setting_is_on(cx: &mut gpui_kit::TestAppContext) {
    let mut world = World::default();
    world.repo("signals");
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.cx.update(desktop::menu_bar::keep_running_without_an_item);

    assert!(VisualTestContext::from_window(ui.handle, ui.cx).simulate_close(), "the window stayed");
    assert!(!in_the_menu_bar(&mut ui));
}

/// Stop Hub and Quit stops the app's hub, then quits, and the app starts no other meanwhile.
#[gpui_kit::test]
fn the_item_s_quit_can_stop_the_app_s_hub_too(cx: &mut gpui_kit::TestAppContext) {
    let stack = Stack::new();
    let mut ui = kept_in_the_menu_bar(cx, &stack);

    open_the_item(&mut ui);
    use_the_item(&mut ui, Some(Choice::Quit));
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("quit-stop-hub");

    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert!(!hub_runs(&stack.hub), "the hub is still running");
}

/// The item's Quit quits with what the menu read as it opened, rather than asking the hub again, so a hub that doesn't
/// answer can't keep the app from quitting. Chosen with nothing read, there's no hub to offer to stop, so with nothing
/// unsent either it quits without asking, and leaves the hub running.
#[gpui_kit::test]
fn the_item_s_quit_waits_on_nothing_the_menu_didn_t_read(cx: &mut gpui_kit::TestAppContext) {
    let (fake, mut ui) = kept_in_the_menu_bar_on_a_fake_hub(cx);

    use_the_item(&mut ui, Some(Choice::Quit));

    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert!(ui.asked().is_none());
    assert!(hub_runs(fake.source()));
}

/// Stopping the app's hub holds the app back from starting one, but not from connecting to one that's running, such as
/// one the command line started.
#[gpui_kit::test]
fn a_hub_started_while_the_app_s_is_stopped_is_connected_to(cx: &mut gpui_kit::TestAppContext) {
    let stack = Stack::new();
    let mut ui = kept_in_the_menu_bar(cx, &stack);
    use_the_item(&mut ui, Some(Choice::Stop));
    ui.wait("the hub to stop", |ui| matches!(ui.view().linking(), Linking::Stopped(StoppedHub::Own)));

    drop(stack.client());
    let view = ui.view.clone();
    ui.cx.update(|cx| view.update(cx, AppView::connect));

    ui.wait("the app to connect", |ui| matches!(ui.view().linking(), Linking::Ready));
}

/// The item shows the app's hub with Stop and Restart. Stop stops it, and the app starts no other, but shows it
/// stopped, until Start starts it again.
#[gpui_kit::test]
fn stopping_the_app_s_hub_from_the_item_keeps_it_stopped_until_it_s_started(cx: &mut gpui_kit::TestAppContext) {
    let stack = Stack::new();
    let mut ui = kept_in_the_menu_bar(cx, &stack);
    open_the_item(&mut ui);
    assert!(offers(&mut ui, Choice::Restart));

    use_the_item(&mut ui, Some(Choice::Stop));

    ui.wait("the hub to stop", |ui| matches!(ui.view().linking(), Linking::Stopped(StoppedHub::Own)));
    assert!(!hub_runs(&stack.hub), "the app started another hub");
    use_the_item(&mut ui, None);
    assert!(offers(&mut ui, Choice::Start));
    use_the_item(&mut ui, Some(Choice::Start));
    ui.wait("the hub to start again", |ui| matches!(ui.view().linking(), Linking::Ready));
    assert!(hub_runs(&stack.hub));
}

/// The workspace showing stays on screen while the app's hub is stopped, with a strip along the window's top that
/// says so with Start, and the hub switcher says Stopped, with Start the hub in its menu. Either starts it.
#[gpui_kit::test]
fn a_stopped_hub_keeps_the_workspace_on_screen_and_offers_start_along_the_top(cx: &mut gpui_kit::TestAppContext) {
    let stack = Stack::new();
    let mut ui = kept_in_the_menu_bar(cx, &stack);
    ui.new_workspace();
    // Stop asks first while the workspace's setup script runs, and this is about stopping, not the question.
    wait_out_setup(&mut ui);

    use_the_item(&mut ui, Some(Choice::Stop));

    ui.wait("the hub to stop", |ui| matches!(ui.view().linking(), Linking::Stopped(StoppedHub::Own)));
    assert!(ui.has("stopped-strip") && ui.has("workspace-title"), "the workspace stays, under the strip");
    assert!(!ui.has("start-hub"), "the pane that takes the workspace's place");
    let switcher = ui.labels_in("hub-switcher");
    assert!(
        switcher.iter().any(|label| label.starts_with("Switch hub: ") && label.ends_with(", Stopped")),
        "{switcher:?}"
    );
    ui.click("start-hub-strip");
    ui.wait("the hub to start again", |ui| matches!(ui.view().linking(), Linking::Ready));
    assert!(!ui.has("stopped-strip"));
    wait_out_setup(&mut ui);

    use_the_item(&mut ui, Some(Choice::Stop));
    ui.wait("the hub to stop again", |ui| matches!(ui.view().linking(), Linking::Stopped(StoppedHub::Own)));
    ui.click("hub-switcher");
    ui.click_menu_item("Start the hub");
    ui.wait("the hub to start from the switcher", |ui| matches!(ui.view().linking(), Linking::Ready));
    assert!(hub_runs(&stack.hub));
}

/// Restart Hub restarts the app's hub, and the app connects to the next one.
#[gpui_kit::test]
fn restarting_the_app_s_hub_from_the_item_connects_to_the_next(cx: &mut gpui_kit::TestAppContext) {
    let stack = Stack::new();
    let mut ui = kept_in_the_menu_bar(cx, &stack);
    let pid = |stack: &Stack| HubAdmin::connect(&stack.hub.paths.socket).and_then(|hub| hub.status()).map(|s| s.pid);
    let before = pid(&stack).unwrap();

    use_the_item(&mut ui, Some(Choice::Restart));

    ui.wait("the next hub", |ui| {
        matches!(ui.view().linking(), Linking::Ready) && pid(&stack).is_ok_and(|now| now != before)
    });
}

/// Stopping the app's hub stops its agents, so Stop asks first while any are at work, saying how many, and stops it
/// once it's answered.
#[gpui_kit::test]
fn stopping_the_app_s_hub_asks_first_while_agents_are_at_work(cx: &mut gpui_kit::TestAppContext) {
    let stack = Stack::new();
    let mut hub = stack.start_stand_in_hub(&["--speaks-this-protocol", "--running", "2"]);
    keep_in_the_menu_bar(&stack.settings_file());
    let mut ui = Ui::open(cx, &stack);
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
