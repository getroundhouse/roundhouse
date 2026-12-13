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
    daemon.client().repo_add(daemon.repo().to_str().unwrap()).unwrap();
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

/// A hub that stops cleanly says first that it stopped the setup, so only a crash leaves it for the next hub.
#[gpui_kit::test]
fn a_setup_cut_off_by_the_hub_crashing_shows_as_failed_after_it_comes_back(cx: &mut TestAppContext) {
    let daemon = TestDaemon::quick_to_find_hub_gone();
    commit_settings(&daemon, "[scripts]\nsetup = \"sleep 60\"\n");
    daemon.client().repo_add(daemon.repo().to_str().unwrap()).unwrap();
    let mut ui = Ui::open(cx, &daemon);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    ui.new_workspace();
    let pane = ui.pane().unwrap();
    ui.wait("setup to start", |ui| ui.cx.read_entity(&pane, |p, _| p.workspace().setup == SetupStatus::Running));

    daemon.crash_hub();

    ui.wait("the new hub to say setup didn't finish", |ui| {
        ui.cx.read_entity(&pane, |p, _| matches!(p.workspace().setup, SetupStatus::Failed { code: None }))
    });
}

#[gpui_kit::test]
fn setup_can_be_stopped_from_the_app(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    commit_settings(&daemon, "[scripts]\nsetup = \"sleep 300\"\n");
    daemon.client().repo_add(daemon.repo().to_str().unwrap()).unwrap();
    let mut ui = Ui::open(cx, &daemon);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    ui.new_workspace();
    let pane = ui.pane().unwrap();
    ui.wait("setup to start", |ui| ui.cx.read_entity(&pane, |p, _| p.workspace().setup == SetupStatus::Running));
    ui.click("stop-setup");
    ui.wait("setup to stop", |ui| {
        ui.cx.read_entity(&pane, |p, _| matches!(p.workspace().setup, SetupStatus::Failed { code: None }))
    });
}
