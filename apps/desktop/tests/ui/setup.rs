#![cfg(test)]

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::model::SetupStatus;

use crate::support::{TestDaemon, Ui, commit_settings};

#[gpui_kit::test]
fn a_failed_setup_is_shown_with_its_log_and_can_be_run_again(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    // Fails until the file it's looking for exists.
    let flag = daemon.dir.path().join("may-succeed");
    commit_settings(&daemon, &format!("[scripts]\nsetup = \"echo from-the-script; test -f {}\"\n", flag.display()));
    test_hub::add_checkout(&daemon.client(), &daemon.repo());
    let mut ui = Ui::open(cx, &daemon);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    ui.new_workspace();
    let pane = ui.pane().unwrap();
    let setup = |ui: &Ui| ui.cx.read_entity(&pane, |p, _| p.workspace().setup);
    ui.wait("setup to fail", |ui| matches!(setup(ui), SetupStatus::Failed { .. }));

    ui.click("setup-log");
    ui.wait("the log", |ui| {
        ui.cx.read_entity(&pane, |p, _| p.setup_log.as_deref().is_some_and(|log| log.contains("from-the-script")))
    });
    ui.click("setup-log");
    assert!(ui.cx.read_entity(&pane, |p, _| p.setup_log.is_none()));

    std::fs::write(&flag, "").unwrap();
    ui.click("rerun-setup");
    ui.wait("setup to succeed", |ui| setup(ui) == SetupStatus::Succeeded);
    ui.frame();
    let gone = ui.cx.update_window(ui.handle, |_, window, _| window.try_find("rerun-setup").is_none()).unwrap();
    assert!(gone);
}

#[gpui_kit::test]
fn setup_can_be_skipped_from_the_app(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    commit_settings(&daemon, "[scripts]\nsetup = \"sleep 300\"\n");
    test_hub::add_checkout(&daemon.client(), &daemon.repo());
    let mut ui = Ui::open(cx, &daemon);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    ui.new_workspace();
    let pane = ui.pane().unwrap();
    ui.wait("setup to start", |ui| ui.cx.read_entity(&pane, |p, _| p.workspace().setup == SetupStatus::Running));
    ui.wait("Skip setup to be on", |ui| ui.has("skip-setup") && ui.on("skip-setup"));
    ui.click("skip-setup");
    ui.wait("setup to end", |ui| {
        ui.cx.read_entity(&pane, |p, _| matches!(p.workspace().setup, SetupStatus::Failed { code: None }))
    });
}
