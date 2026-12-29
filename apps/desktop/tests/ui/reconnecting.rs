#![cfg(test)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use desktop::app::Linking;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::calls::Call;
use protocol::capability::settings::Settings;
use protocol::fixtures::{plan_mode, typed_command};
use protocol::model::{AgentKind, SessionStatus};
use test_hub::{TestHub, ask_about_call};

use crate::support::{Diff, TIMEOUT, TestDaemon, Ui};

#[gpui_kit::test]
fn losing_the_hub_starts_a_new_one_and_picks_up_where_it_left_off_with_whats_typed(cx: &mut TestAppContext) {
    let daemon = TestDaemon::quick_to_find_hub_gone();
    test_hub::add_checkout(&daemon.client(), &daemon.repo());
    let mut ui = Ui::open(cx, &daemon);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    let id = ui.new_workspace();
    let first = ui.active_chat();
    ui.paste_text("say:before");
    ui.press("enter");
    ui.wait_idle_with("the first turn", |text| text.contains("before"));
    let second = ui.new_chat();
    ui.paste_text("say:from the second chat");
    ui.show_chat(&first);
    ui.frame();
    ui.paste_text("say:after");
    std::fs::write(ui.worktree(&id).join("a.txt"), "one\ntwo\n").unwrap();
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    ui.input("Why");
    let (pane, transcript) = (ui.pane().unwrap(), ui.transcript().unwrap());

    let pid = daemon.crash_hub();

    ui.wait_for_new_hub(&daemon, pid);
    assert_eq!(ui.pane().unwrap().entity_id(), pane.entity_id(), "the same workspace view");
    assert_eq!(ui.transcript().unwrap().entity_id(), transcript.entity_id(), "the same chat's view");
    ui.input(" two?");
    ui.press("enter");
    let client = daemon.client();
    ui.wait_saying(
        "the comment to be saved",
        |_| test_hub::listed_comments(&client, &id).iter().map(|c| c.text.clone()).collect::<Vec<_>>() == ["Why two?"],
        |ui| format!("error {:?}", ui.view().latest_error()),
    );
    assert_eq!(ui.composer_text(), "say:after", "the first chat's draft");
    ui.wait("the history", |ui| ui.assistant_text().contains("before"));
    ui.show_chat(&second);
    ui.frame();
    assert_eq!(ui.composer_text(), "say:from the second chat", "the second chat's draft");
    ui.press("enter");
    ui.wait_idle_with("the second chat's reply", |text| text.contains("from the second chat"));
    ui.show_chat(&first);
    ui.frame();
    ui.press("enter");
    ui.wait_idle_with("the first chat's next turn", |text| text.contains("after"));
}

#[gpui_kit::test]
fn after_a_reconnect_panes_catch_up_when_shown_and_an_archived_ones_goes(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    test_hub::add_checkout(&daemon.client(), &daemon.repo());
    let real = daemon.without_a_daemon();
    let mut ui = Ui::open(cx, &daemon);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    let archived = ui.new_workspace();
    let hidden = ui.new_workspace();
    ui.paste_text("say:still here");
    let hidden_diff = open_empty_diff(&mut ui);
    let shown = ui.new_workspace();
    let shown_diff = open_empty_diff(&mut ui);
    ui.lose_the_hub(&daemon);
    // A kept pane does nothing until there's a connection for it, even when a shortcut reaches the window.
    ui.cx.update_window(ui.handle, |_, window, cx| window.blur(cx)).unwrap();
    ui.frame();
    ui.press("secondary-shift-b");
    assert!(ui.changes_open());
    let client = local_hub::connect_or_start(daemon.runtime(), &daemon.hub.paths, &real, "test").unwrap();
    client.workspace_archive(&archived, false).unwrap();
    for id in [&hidden, &shown] {
        std::fs::write(ui.worktree(id).join("a.txt"), "one\nchanged while away\n").unwrap();
    }

    ui.click("try-hub-again");

    ui.wait("the pane on screen to catch up", |ui| {
        matches!(ui.view().linking(), Linking::Ready) && shows_changes(ui, &shown_diff)
    });
    assert!(!ui.view().panes.contains_key(&archived));
    assert!(!shows_changes(&ui, &hidden_diff), "it waits until it's shown");
    ui.click(SharedString::from(format!("workspace-{hidden}")));
    ui.wait("the other pane to catch up once shown", |ui| shows_changes(ui, &hidden_diff));
    assert_eq!(ui.composer_text(), "say:still here");
}

#[gpui_kit::test]
fn a_startup_failure_hides_the_workspace_list_until_the_hub_comes_back(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    test_hub::add_checkout(&daemon.client(), &daemon.repo());
    let real = daemon.without_a_daemon();
    let mut ui = Ui::open(cx, &daemon);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    let behind = ui.new_workspace();
    let diff = open_empty_diff(&mut ui);
    ui.new_workspace();
    assert!(ui.on("sidebar-add"), "with a hub, a project can be added");
    ui.lose_the_hub(&daemon);
    assert_eq!(ui.view().records().projects().len(), 1, "the repository is kept");
    assert!(ui.has("hub-switcher"));
    assert!(!ui.has("sidebar-add"));
    assert!(!ui.has("toggle-sidebar"));
    assert!(!ui.has(SharedString::from(format!("workspace-{behind}"))));
    local_hub::connect_or_start(daemon.runtime(), &daemon.hub.paths, &real, "test").unwrap();
    ui.click("try-hub-again");
    ui.wait("the hub to come back", |ui| matches!(ui.view().linking(), Linking::Ready));
    assert!(ui.has("toggle-sidebar"));
    ui.lose_the_hub(&daemon);
    std::fs::write(ui.worktree(&behind).join("a.txt"), "one\nchanged while away\n").unwrap();

    local_hub::connect_or_start(daemon.runtime(), &daemon.hub.paths, &real, "test").unwrap();
    ui.click("try-hub-again");
    ui.wait("the list to return", |ui| ui.has(SharedString::from(format!("workspace-{behind}"))));
    ui.click(SharedString::from(format!("workspace-{behind}")));
    ui.wait("it to catch up", |ui| matches!(ui.view().linking(), Linking::Ready) && shows_changes(ui, &diff));
    assert_eq!(ui.view().latest_error(), None);
}

fn open_empty_diff(ui: &mut Ui<'_>) -> Diff {
    let diff = ui.open_changes();
    assert!(!shows_changes(ui, &diff));
    diff
}

fn shows_changes(ui: &Ui<'_>, diff: &Diff) -> bool {
    ui.cx.read_entity(&diff.review, |r, _| r.listing().is_some_and(|listing| listing.changed() > 0))
}

#[gpui_kit::test]
fn a_failed_connection_can_be_tried_again(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    let real = daemon.without_a_daemon();
    let mut ui = Ui::open_without_waiting(cx, &daemon);
    ui.wait("the failure", |ui| matches!(ui.view().linking(), Linking::Failed(_)));
    let _hub = local_hub::connect_or_start(daemon.runtime(), &daemon.hub.paths, &real, "test").unwrap();

    ui.click("try-hub-again");

    ui.wait("the connection", |ui| matches!(ui.view().linking(), Linking::Ready));
}

fn workspace_with_model_discovery() -> (TestHub, protocol::model::WorkspaceId) {
    let agent = protocol::fixtures::claude();
    let catalog = protocol::fixtures::claude_models();
    let offer = test_hub::AgentOffer::discoverable(agent, None);
    let hub = TestHub::builder().scripted_agent().agent_offers(vec![offer]).build();
    let repo = hub.project("signals");
    hub.offer_models(AgentKind::Claude, &catalog);
    hub.on_model_preflight(move |_, _, _| Ok(catalog.clone()));
    let workspace = hub.workspace(&repo, "ledger");
    (hub, workspace)
}

#[gpui_kit::test]
fn an_approval_waiting_when_the_app_opens_can_be_answered(cx: &mut TestAppContext) {
    let (hub, workspace) = workspace_with_model_discovery();
    let ran = Arc::new(AtomicBool::new(false));
    let ran_in_turn = Arc::clone(&ran);
    hub.queue_turn(move |mut turn| {
        let ran = Arc::clone(&ran_in_turn);
        async move {
            let call = Call::Command(typed_command("echo answered > answered.txt"));
            let (_, decision) = ask_about_call(&mut turn, call.clone(), Asks::Call { call }).await;
            if matches!(decision, Some(Decision::Allow { .. })) {
                ran.store(true, Ordering::SeqCst);
                turn.say("answered");
            }
        }
    });
    let client = hub.connect("elsewhere").unwrap();
    let session = client
        .session_create(
            &workspace,
            AgentKind::Claude,
            Settings { mode: Some(plan_mode()), ..Settings::default() },
            None,
        )
        .unwrap();
    client.session_prompt(&session.id, "run it", None).unwrap();
    waiting::thread::until(TIMEOUT, "the agent never asked", || {
        test_hub::listed_session(&client, &session.id).status == SessionStatus::WaitingApproval
    });

    let refused = Arc::new(AtomicBool::new(false));
    let once = refused.clone();
    let gate = waiting::Gate::closed();
    let first = gate.clone();
    let connect = hub.connector_allowing(move |request| {
        // The records feed needs a snapshot of the same catalog to connect. Either read can arrive first.
        let watch = request.method.name == "AgentCatalog.current" && request.watching;
        let deny = watch && !once.swap(true, Ordering::SeqCst);
        let first = first.clone();
        async move {
            if deny {
                first.opened().await;
            }
            !deny
        }
    });
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(connect));
    ui.wait("the transcript while the catalog is pending", |ui| {
        refused.load(Ordering::SeqCst) && ui.transcript().is_some()
    });
    ui.allow_tool_use();
    ui.wait_idle_with("the tool to run", |text| text.contains("answered"));
    assert!(ran.load(Ordering::SeqCst));
    gate.open();
    ui.wait("a refused model list", |ui| ui.texts_shown().contains("Retry"));
    ui.click("load-models");
    ui.wait("the picker in the same chat", |ui| !ui.has("load-models") && ui.has("model-picker"));
    assert_eq!(ui.active_chat(), session.id);
}

#[gpui_kit::test]
fn losing_the_hub_with_nothing_open_still_reconnects(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let mut ui = Ui::open(cx, &daemon);
    assert!(ui.pane().is_none());
    let pid = daemon.crash_hub();
    ui.wait_for_new_hub(&daemon, pid);
    test_hub::add_checkout(&daemon.client(), &daemon.repo());
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
}

/// Enter waits, since the hub may be one being stopped, which would take the prompt and then cut its agent off.
#[gpui_kit::test]
fn whats_typed_while_the_hub_restarts_is_kept_and_waits_to_be_sent(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    test_hub::add_checkout(&daemon.client(), &daemon.repo());
    let mut ui = Ui::open(cx, &daemon);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    ui.new_workspace();
    ui.input("say:be");
    let pid = daemon.client().hub_status().unwrap().pid;

    // Keep the old hub available so a mistaken send would succeed. Press Enter before any pending link update runs.
    let link = ui.view().hub().hold_the_link();
    ui.cx.update(|cx| ui.view.update(cx, |view, cx| view.restart_hub(pid, cx)));
    assert!(matches!(ui.view().linking(), Linking::Connecting));
    ui.press_at_once(&["f", "o", "r", "e", "enter"]);

    assert_eq!(ui.composer_text(), "say:before", "typed, and not sent");
    drop(link);
    ui.wait_for_new_hub(&daemon, pid);
    assert_eq!(ui.composer_text(), "say:before");
    assert!(ui.events().is_empty(), "nothing reached either hub");
    ui.press("enter");
    ui.wait_idle_with("the reply", |text| text.contains("before"));
}

/// The app still open as a test ends connects again as the test stops its hub, which would start a hub nothing stops.
#[gpui_kit::test]
fn a_test_that_ends_with_its_app_open_leaves_no_hub_running(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let mut ui = Ui::open(cx, &daemon);
    let (dir, paths) = (daemon.dir.path().to_path_buf(), daemon.hub.paths.clone());

    drop(daemon);

    ui.wait("the app to be refused a hub", |ui| matches!(ui.view().linking(), Linking::Failed(_)));
    let runtime = client_dial::ClientRuntime::new("reconnecting-test").unwrap();
    assert!(local_hub::connect_local(runtime.handle(), &paths, "test").is_err(), "no hub is running there");
    assert!(!dir.exists(), "nothing made its directory again");
}
