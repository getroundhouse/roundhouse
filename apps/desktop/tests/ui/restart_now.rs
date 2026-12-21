#![cfg(test)]

use desktop::app::{Linking, UpdateQuestion};
use gpui_kit::TestAppContext;

use crate::other_hubs::{on_its_own_build, wait_for_the_apps_own_hub};
use crate::support::{TestDaemon, Ui};

#[gpui_kit::test]
fn an_update_finishes_by_itself_while_the_dialog_asks_whether_to_restart_now(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let mut older =
        daemon.start_stand_in_hub(&["--speaks-this-protocol", "--build", "1", "--running", "1", "--setups", "1"]);
    let mut ui = Ui::open(cx, &daemon);
    ask_to_finish(&mut ui);

    older.set_setups(0);

    wait_for_the_apps_own_hub(&mut ui, &mut older);
    assert_eq!(ui.view().update_question, None);
    assert!(!ui.has_dialog(), "the dialog goes with the hub it asked about");
}

#[gpui_kit::test]
fn restart_now_asks_even_when_a_pending_prompt_is_invisible_in_status(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let mut older =
        daemon.start_stand_in_hub(&["--speaks-this-protocol", "--build", "1", "--setups", "1", "--pending-prompt"]);
    let mut ui = Ui::open(cx, &daemon);
    older.set_setups(0);

    assert_eq!(
        ask_to_finish(&mut ui),
        "The hub is still restarting. Stopping it now can interrupt work still under way."
    );
    assert!(older.0.try_wait().unwrap().is_none());
    ui.click("restart-now-confirm");

    wait_for_the_apps_own_hub(&mut ui, &mut older);
    assert!(!older.restarted());
}

#[gpui_kit::test]
fn restart_now_says_when_what_it_cuts_off_is_something_else_using_the_older_hub(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let mut older = daemon.start_stand_in_hub(&["--speaks-this-protocol", "--build", "1", "--requests", "1"]);
    let mut ui = Ui::open(cx, &daemon);

    let detail = ask_to_finish(&mut ui);

    assert!(detail.ends_with("such as creating or archiving a workspace. Restarting now cuts that off."), "{detail}");
    assert!(older.0.try_wait().unwrap().is_none());
    ui.click("restart-now-confirm");
    wait_for_the_apps_own_hub(&mut ui, &mut older);
}

#[gpui_kit::test]
fn an_update_can_be_finished_from_the_sidebar_while_agents_run_on_the_older_hub(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let mut older =
        daemon.start_stand_in_hub(&["--speaks-this-protocol", "--build", "1", "--running", "1", "--setups", "1"]);
    let mut ui = Ui::open(cx, &daemon);
    older.set_running(3);

    let detail = ask_to_finish(&mut ui);
    assert!(
        detail.starts_with("This stops the 3 agents and 1 setup script still running on the previous version."),
        "{detail}"
    );
    assert!(ui.has_dialog());
    ui.click("restart-now-confirm");

    // The older hub's process ends apart from the app hearing its connection go, so a connection that's ready can still
    // be the older hub's, whose card is still drawn. It's the app's own hub that's waited for.
    ui.wait("a new hub", |ui| {
        older.0.try_wait().unwrap().is_some()
            && matches!(ui.view().linking(), Linking::Ready)
            && on_its_own_build(&ui.build_line())
    });
    assert!(daemon.client().hub_status().unwrap().on_demand, "the app started this one because it needed it");
    assert!(!ui.has("finish-update"), "the new hub is this app's own build");
}

#[gpui_kit::test]
fn return_restarts_now(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let mut older =
        daemon.start_stand_in_hub(&["--speaks-this-protocol", "--build", "1", "--running", "1", "--setups", "1"]);
    let mut ui = Ui::open(cx, &daemon);

    ask_to_finish(&mut ui);
    ui.press("enter");

    ui.wait("the older hub to stop", |_| older.0.try_wait().unwrap().is_some());
}

#[gpui_kit::test]
fn not_now_leaves_the_older_hub_running(cx: &mut TestAppContext) {
    let hub = test_hub::TestHub::builder()
        .build_info(test_hub::HubBuild::older("0.9.0", test_hub::BUILD_NUMBER - 1, true))
        .build();
    hub.keep_alive(hub.hub().hold_request());
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, protocol::model::SessionStatus::Running, Vec::new());
    let asked = hub.asked();
    let mut ui = Ui::open_on(cx, &hub);

    ask_to_finish(&mut ui);
    ui.click("restart-now-not-now");

    assert!(!ui.has_dialog());
    assert_eq!(ui.view().update_question, None);
    assert!(matches!(ui.view().linking(), Linking::Ready));
    assert_eq!(asked.count("Hub.shutdown"), 0);
    assert_eq!(asked.count("Hub.restart"), 1);
    assert!(ui.has("finish-update"), "the card is as it was, so it can still be restarted later");

    ask_to_finish(&mut ui);
    ui.press("escape");

    assert!(!ui.has_dialog());
    assert_eq!(ui.view().update_question, None);
    assert_eq!(asked.count("Hub.shutdown"), 0);
}

#[gpui_kit::test]
fn finishing_after_the_older_hub_has_gone_leaves_the_new_one_alone(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let _older =
        daemon.start_stand_in_hub(&["--speaks-this-protocol", "--build", "1", "--running", "1", "--setups", "1"]);
    let mut ui = Ui::open(cx, &daemon);
    ask_to_finish(&mut ui);
    let Some(UpdateQuestion::Finish(said)) = ui.view().update_question.clone() else { panic!("no question") };

    local_hub::stop_hub(daemon.runtime(), &daemon.hub.paths).unwrap();
    ui.wait("the app's own hub", |ui| {
        matches!(ui.view().linking(), Linking::Ready) && on_its_own_build(&ui.build_line())
    });
    let pid = daemon.client().hub_status().unwrap().pid;
    assert!(!ui.has_dialog(), "the dialog went with the hub it asked about");
    ui.cx.update(|cx| ui.view.update(cx, |view, cx| view.finish_update_now(&said, cx)));
    ui.frame();

    assert!(matches!(ui.view().linking(), Linking::Ready));
    assert_eq!(daemon.client().hub_status().unwrap().pid, pid);
}

#[gpui_kit::test]
fn finishing_now_asks_again_when_more_has_started_since_it_asked(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    daemon.hub.build_number = Some(2);
    let mut older =
        daemon.start_stand_in_hub(&["--speaks-this-protocol", "--build", "1", "--running", "1", "--setups", "1"]);
    let mut ui = Ui::open(cx, &daemon);
    assert!(ask_to_finish(&mut ui).starts_with("This stops the 1 agent "));
    let mut confirm = |change: &str| {
        ui.click("restart-now-confirm");
        ui.wait("the question again", |ui| question_detail(ui).is_some_and(|d| d.contains(change)));
    };
    older.set_running(2);
    confirm("2 agents");
    older.set_setups(2);
    confirm("2 setup scripts");
    older.set_terminals(2);
    confirm("2 terminals");
    assert!(older.0.try_wait().unwrap().is_none());
    ui.click("restart-now-confirm");
    wait_for_the_apps_own_hub(&mut ui, &mut older);
}

fn ask_to_finish(ui: &mut Ui<'_>) -> String {
    ui.click("finish-update");
    ui.wait("the question", |ui| question_detail(ui).is_some());
    question_detail(ui).unwrap()
}

fn question_detail(ui: &Ui<'_>) -> Option<String> {
    let question = ui.view().update_question.clone()?;
    assert!(matches!(question, UpdateQuestion::Finish(_)));
    assert_eq!(question.title(), "Restart now?");
    Some(question.detail())
}
