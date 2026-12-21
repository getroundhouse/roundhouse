use gpui_kit::TestAppContext;
use protocol::model::{AgentKind, SessionStatus};
use test_hub::{PreflightAnswer, TestHub};

use crate::support::Ui;

#[gpui_kit::test]
fn unconfigured_agents_are_hidden_from_pickers_levels_and_new_tab_menu(cx: &mut TestAppContext) {
    let hub = TestHub::builder().agent_offers(crate::support::agent_offers()).build();
    hub.offer_models(AgentKind::Claude, &protocol::fixtures::claude_models());
    hub.on_preflight_answer(|agent, _, _| match agent {
        AgentKind::Claude => Ok(PreflightAnswer::Found { catalog: protocol::fixtures::claude_models(), account: None }),
        _ => Ok(PreflightAnswer::NotLoggedIn),
    });
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace and catalog", |ui| ui.transcript().is_some() && ui.has(("current-model-level", 4usize)));

    // Only Claude is configured, so + shows a single New chat row rather than per-agent rows.
    ui.click("new-tab");
    ui.wait("the new-tab menu", |ui| ui.texts_shown().contains("New chat"));
    let menu = ui.texts_shown();
    assert!(!menu.contains("New Codex chat"), "{menu}");
    assert!(!menu.contains("New Antigravity chat"), "{menu}");
    ui.press("escape");

    // New Workspace model picker hides unconfigured agents from both Levels and Models/filter.
    ui.open_new_workspace();
    ui.wait("Claude level 4", |ui| ui.has(("model-level", 4usize)));
    ui.click("new-workspace-model");
    ui.wait("levels list", |ui| ui.has(("level-choice", 0usize)));
    let levels = ui.texts_shown();
    assert!(!levels.contains("Codex"), "{levels}");
    assert!(!levels.contains("Antigravity"), "{levels}");

    ui.click("picker-models");
    ui.click("filter-agents");
    ui.wait("filter menu", |ui| ui.texts_shown().contains("Claude Code"));
    let filter = ui.texts_shown();
    assert!(!filter.contains("Codex"), "{filter}");
    assert!(!filter.contains("Antigravity"), "{filter}");
}

#[gpui_kit::test]
fn new_workspace_shows_loading_while_checking_and_no_agents_once_all_are_unconfigured(cx: &mut TestAppContext) {
    let hub = TestHub::builder().agent_offers(crate::support::agent_offers()).build();
    hub.project("signals");
    let (release_tx, release_rx) = flume::bounded::<()>(1);
    hub.on_preflight_answer(move |_, _, _| {
        let _ = release_rx.recv();
        Ok(PreflightAnswer::NotLoggedIn)
    });
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the project", |ui| ui.view().records().projects().len() == 1);
    ui.open_new_workspace();

    ui.wait("loading state while checking ambient logins", |ui| {
        ui.texts_shown().contains("Loading models…") && !ui.on("new-workspace-create")
    });
    ui.click("new-workspace-model");
    ui.wait("picker loading status", |ui| ui.label("agent-model-status").as_deref() == Some("Loading models…"));

    drop(release_tx);
    ui.wait("zero configured state", |ui| {
        ui.label("agent-model-status").as_deref() == Some("No agents configured. Connect an account in Settings.")
    });
    assert!(ui.texts_shown().contains("No agents configured"));
    assert!(!ui.on("new-workspace-create"));
}
