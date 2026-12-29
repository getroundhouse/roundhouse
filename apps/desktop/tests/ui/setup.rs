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
    ui.wait("recovery after skipping", |ui| ui.has("rerun-setup") && !ui.has("skip-setup"));
}

#[gpui_kit::test]
fn the_first_prompt_keeps_one_setup_line_as_the_agent_starts_and_the_script_runs_again(cx: &mut TestAppContext) {
    use parking_lot::Mutex;
    use protocol::event::EventBody;
    use protocol::worker::setup::{SetupOutcome, SetupWorkspace};
    use test_hub::{TestHub, WorkerAnswer};
    use tokio::sync::oneshot;

    let hub = TestHub::scripted();
    hub.project("signals");
    let (end, result) = oneshot::channel();
    let (finish, next) = oneshot::channel();
    let outcomes = Mutex::new([result, next].into_iter());
    hub.on_worker_request(move |_: &SetupWorkspace| Some(WorkerAnswer::Later(outcomes.lock().next()?)));
    hub.on_prompt(|mut turn| async move {
        turn.say("I'll start with the sidebar.");
    });
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the project", |ui| ui.view().records().projects().len() == 1);
    ui.open_new_workspace();
    ui.input("Show pull requests");
    ui.press("enter");
    ui.wait_for_a_new_workspace(0);
    ui.wait("setup to start", |ui| ui.has("skip-setup") && ui.on("skip-setup"));
    ui.play(look::motion::PANEL);
    let bubble = ui.shown("bubble/").remove(0);
    let prompt = ui.bounds(bubble);
    let line = ui.bounds("setup-log");
    let row = ui.cx.update_window(ui.handle, |_, window, _| look::RowSize::Small.height(window)).unwrap();
    assert_eq!(line.center().y - prompt.bottom(), look::Space::Large.size() + row / 2.0);
    assert!(ui.shown("prompt-note/").is_empty());
    assert!(!ui.has("working-line"));
    ui.input("Another question");

    end.send(Ok(SetupOutcome::Exited(1))).unwrap();
    ui.wait_idle_with("the agent to reply despite setup", |text| text.contains("sidebar"));
    ui.wait("recovery", |ui| ui.has("rerun-setup"));
    assert_eq!(ui.bounds("setup-log").top(), line.top());
    let chat = ui.transcript().unwrap();
    let copied = ui.cx.read_entity(&chat, |t, _| t.all_as_copied());
    assert!(!copied.contains("setup didn't finish"), "{copied}");
    assert!(ui.events().iter().any(
        |event| matches!(&event.body, EventBody::Notice { message, .. } if message.contains("setup didn't finish"))
    ));

    ui.click("setup-log");
    ui.click("rerun-setup");
    ui.wait("the second attempt", |ui| ui.has("skip-setup") && ui.on("skip-setup"));
    assert_eq!(ui.bounds("setup-log").top(), line.top());
    finish.send(Ok(SetupOutcome::Exited(0))).unwrap();
    ui.wait("the setup line to clear", |ui| !ui.has("setup-log"));
    assert_eq!(ui.composer_text(), "Another question");
    assert_eq!(ui.events().iter().filter(|event| matches!(event.body, EventBody::UserPrompt { .. })).count(), 1);
}

#[gpui_kit::test]
fn setup_in_a_restored_workspace_stays_after_its_existing_replies(cx: &mut TestAppContext) {
    use protocol::model::SessionStatus;
    use test_hub::events::{finished_turn, text, turn_ending_with, user_prompt};

    let hub = test_hub::TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let mut events = Vec::new();
    let replies = (0..60).map(|i| text(&format!("msg-{i}"), "The ledger has another entry."));
    turn_ending_with(&mut events, user_prompt("Read the ledger"), replies, finished_turn(12, 0.04));
    let chat = hub.chat(&workspace, SessionStatus::Idle, events);
    hub.update_workspace(&workspace, |ws| ws.setup = SetupStatus::Running);
    let mut ui = crate::support::open_on_the_chat(cx, &hub, &chat);
    ui.wait("setup beside the latest reply", |ui| ui.has("setup-log") && ui.shown("bubble/").is_empty());
    hub.update_workspace(&workspace, |ws| ws.setup = SetupStatus::Failed { code: Some(1) });
    ui.wait("recovery in reach", |ui| ui.has("rerun-setup"));
}
