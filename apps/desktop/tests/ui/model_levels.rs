use gpui_kit::TestAppContext;
use protocol::capability::settings::Speed;
use protocol::client::agent_catalog::AgentCatalogClient;
use protocol::model::{ModelName, SessionStatus};
use test_hub::TestHub;

use crate::support::{one_chat, open_on_the_chat};

fn codex_without_astra() -> test_hub::AgentOffer {
    let mut codex = protocol::fixtures::claude();
    codex.kind = protocol::model::AgentKind::Codex;
    codex.name = "Codex".into();
    let offer = protocol::fixtures::offer(
        "meadow",
        "Meadow",
        &[protocol::capability::settings::Effort::High],
        protocol::capability::settings::Effort::High,
    );
    let catalog = protocol::capability::settings::ModelCatalog { offered: vec![offer], default_model: None };
    test_hub::AgentOffer::static_models(codex, catalog)
}

#[gpui_kit::test]
fn level_shortcuts_and_manual_choices_leave_the_prompt_ready_to_finish(cx: &mut TestAppContext) {
    use protocol::model_scale::ScaleLevelId;
    use protocol::prompt::SelectionOrigin;

    let mut models = protocol::fixtures::claude_models();
    models.offered.iter_mut().find(|o| o.model.as_str() == "haiku").unwrap().speeds = vec![Speed::Fast];
    let fable = models.offered.iter_mut().find(|o| o.model.as_str() == "fable").unwrap();
    fable.resolved_model = Some(ModelName::named("claude-fable-5-2"));
    let agent = test_hub::AgentOffer::static_models(protocol::fixtures::claude(), models);
    let hub = TestHub::builder().agent_offers(vec![agent, codex_without_astra()]).build();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the scale", |ui| ui.has(("current-model-level", 4usize)));
    ui.input("Investigate");
    ui.press("secondary-4");
    ui.wait("the first available model at 4", |ui| {
        ui.label("model-picker").as_deref() == Some("Fable Medium") && ui.on("send")
    });
    let origin = || hub.session(&chat).unwrap().composer.unwrap().origin;
    assert_eq!(origin(), SelectionOrigin::Level(ScaleLevelId(4)));
    ui.press("secondary-j");
    assert!(ui.label(("level-choice", 0usize)).unwrap().contains("Unavailable"));
    assert_eq!(ui.label(("level-choice", 1usize)).as_deref(), Some("Fable Medium · Claude Code · First available"));
    // Antigravity is unconfigured on this hub, so Neon is omitted and Opus shifts to index 2.
    assert!(!ui.has(("level-choice", 3usize)));
    ui.click(("level-choice", 2usize));
    ui.wait("the alternative at 4", |ui| {
        ui.label("model-picker").as_deref() == Some("Opus Extra high") && ui.on("send")
    });
    assert_eq!(origin(), SelectionOrigin::Manual);
    ui.click(("current-model-level", 4usize));
    ui.wait("back to the first available", |ui| {
        ui.label("model-picker").as_deref() == Some("Fable Medium") && ui.on("send")
    });
    ui.press("secondary-j");
    ui.input("low haiku");
    assert!(ui.has(("model-speed", 1usize)));
    ui.press("shift-tab");
    ui.press("down");
    assert_eq!(ui.label("model-picker").as_deref(), Some("Fable Medium"));
    ui.press("enter");
    ui.wait("the unranked choice", |ui| ui.label("model-picker").as_deref() == Some("Haiku Low Fast") && ui.on("send"));
    assert_eq!(hub.session(&chat).unwrap().composer_selection().speed, Speed::Fast);
    ui.hover("model-picker");
    ui.wait_out_a_tooltip();
    assert_eq!(ui.label("no-model-level").as_deref(), Some("No level"));
    assert!(!ui.has(("model-level", 1usize)));
    ui.press("secondary-j");
    assert!(ui.has("filter-agents"), "an unranked choice opens Models");
    ui.press("escape");
    ui.press("alt-secondary-right");
    ui.wait("onto the scale", |ui| ui.on("send") && origin() == SelectionOrigin::Level(ScaleLevelId(1)));
    ui.input(" this");
    assert_eq!(ui.composer_text(), "Investigate this");
    assert!(ui.events().is_empty());
}

#[gpui_kit::test]
fn resetting_returns_to_the_exact_choice_even_when_its_level_would_pick_another_model(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let original = protocol::prompt::ModelSelection::execution(&hub.session(&chat).unwrap());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the scale", |ui| ui.has(("current-model-level", 4usize)));
    ui.input("Keep this");
    ui.press("secondary-4");
    ui.wait("the first choice at 4", |ui| ui.label("model-picker").as_deref() == Some("Fable Medium") && ui.on("send"));
    ui.press(if cfg!(target_os = "macos") { "secondary-escape" } else { "secondary-0" });
    ui.wait("the original choice at 4", |ui| {
        ui.on("send") && ui.label("model-picker").as_deref() == Some("Opus Extra high")
    });
    assert_eq!(hub.session(&chat).unwrap().composer_selection(), original);
    ui.input(" draft");
    assert_eq!(ui.composer_text(), "Keep this draft");
    assert!(ui.events().is_empty());
}

#[gpui_kit::test]
fn revealing_levels_keeps_the_model_and_send_in_place(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the scale", |ui| ui.has(("current-model-level", 4usize)));
    ui.input("Keep this");
    ui.press("secondary-4");
    ui.wait("the shortcut", |ui| ui.on("send") && ui.has(("model-level", 1usize)));
    assert!(ui.has(("model-level", 1usize)));
    ui.hover(("model-level", 1usize));
    ui.wait_out_a_tooltip();
    assert!(ui.has(("model-level", 1usize)), "the pointer keeps the keyboard preview open");
    ui.hover("model-picker");
    ui.wait_out_a_tooltip();
    assert!(!ui.has(("model-level", 1usize)));
    let button = ui.bounds("model-picker");
    let send = ui.bounds("send");
    ui.hover(("current-model-level", 4usize));
    ui.wait_out_a_tooltip();
    assert_eq!(ui.bounds("model-picker"), button);
    assert_eq!(ui.bounds("send"), send);
    let level = ui.bounds(("model-level", 3usize));
    assert!(level.left() > button.right());
    assert_eq!(level.center().y, button.center().y);
    ui.click(("model-level", 3usize));
    ui.wait("the clicked level", |ui| ui.on("send") && ui.has(("current-model-level", 3usize)));
    assert_eq!(ui.composer_text(), "Keep this");
}

#[gpui_kit::test]
fn the_level_track_slides_to_the_right_and_back_without_moving_the_model(cx: &mut TestAppContext) {
    use look::motion::PANEL;
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the scale", |ui| ui.has(("current-model-level", 4usize)));
    ui.allow_motion();
    slides(&mut ui, ("current-model-level", 4usize));

    ui.press("secondary-j");
    ui.input("low haiku");
    ui.press("enter");
    ui.wait("a model with no level", |ui| ui.label("model-picker").as_deref() == Some("Haiku Low") && ui.on("send"));
    ui.play(PANEL);
    slides(&mut ui, "no-model-level");
    assert!(!ui.has(("model-level", 1usize)));
}

/// `collapsed` is what the closed track holds.
fn slides(ui: &mut crate::support::Ui, collapsed: impl Into<gpui_kit::ElementId>) {
    use look::motion::PANEL;
    let current = collapsed.into();
    let button = ui.bounds("model-picker");
    let closed = ui.bounds("level-track");
    assert_eq!(closed, ui.bounds(current.clone()));
    ui.hover(current.clone());
    ui.play(PANEL / 4);
    let opening = ui.bounds("level-track");
    assert_eq!(opening.left(), closed.left());
    assert!(opening.right() > closed.right());
    assert!(opening.contains(&ui.bounds(current).center()));
    assert_eq!(ui.bounds("model-picker"), button);
    ui.play(PANEL);
    let open = ui.bounds("level-track");
    assert!(open.right() > opening.right());
    assert_eq!(open.left(), closed.left());
    assert_eq!(ui.bounds("model-picker"), button);
    ui.hover("model-picker");
    ui.play(PANEL / 4);
    let closing = ui.bounds("level-track");
    assert!(closing.right() < open.right() && closing.right() > closed.right());
    ui.play(PANEL);
    assert_eq!(ui.bounds("level-track"), closed);
    assert_eq!(ui.play(PANEL), 0, "the scale stops requesting frames");
}

#[gpui_kit::test]
fn the_level_arrows_skip_missing_models_and_stop_at_the_ends(cx: &mut TestAppContext) {
    let mut models = protocol::fixtures::claude_models();
    models.offered.retain(|o| matches!(o.model.as_str(), "sonnet" | "fable"));
    models.default_model = Some(ModelName::named("sonnet"));
    let agent = test_hub::AgentOffer::static_models(protocol::fixtures::claude(), models);
    let hub = TestHub::builder().agent_offers(vec![agent]).build();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the scale", |ui| ui.has(("current-model-level", 4usize)));
    ui.input("Keep this");
    ui.press("secondary-1");
    ui.wait("the first level", |ui| ui.has(("current-model-level", 1usize)) && ui.on("send"));
    ui.press("alt-secondary-left");
    ui.wait_for_commands();
    assert!(ui.has(("current-model-level", 1usize)));
    ui.press("alt-secondary-right");
    ui.wait("past the two unavailable levels", |ui| ui.has(("current-model-level", 4usize)) && ui.on("send"));
    ui.press("alt-secondary-left");
    ui.wait("back past them", |ui| ui.has(("current-model-level", 1usize)) && ui.on("send"));
    ui.press("secondary-k");
    ui.input("> raise model level");
    ui.press("enter");
    ui.wait("the palette choice", |ui| ui.has(("current-model-level", 4usize)) && ui.on("send"));
    ui.press("alt-secondary-right");
    ui.wait("the highest level", |ui| ui.has(("current-model-level", 5usize)) && ui.on("send"));
    ui.press("alt-secondary-right");
    ui.wait_for_commands();
    assert!(ui.has(("current-model-level", 5usize)));
    assert_eq!(ui.composer_text(), "Keep this");
}

#[gpui_kit::test]
fn manage_opens_the_browsed_level_and_saves_without_changing_the_chat(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let original = hub.session(&chat).unwrap().composer_selection();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the scale", |ui| ui.has(("current-model-level", 4usize)));
    ui.input("Keep the draft");
    ui.click("model-picker");
    ui.click(("browse-level", 2usize));
    ui.click("manage-models");
    ui.wait("the three choices at level 2", |ui| ui.has(("model-actions", 2usize)));
    assert!(!ui.has(("model-actions", 3usize)));
    ui.click("add-model");
    ui.input("opus max");
    ui.press("enter");
    ui.wait("the custom scale", |ui| ui.on("restore-levels") && ui.has(("model-actions", 3usize)));
    ui.click("settings-back");
    ui.wait("the chat", |ui| ui.has("model-picker"));
    assert_eq!(ui.composer_text(), "Keep the draft");
    assert_eq!(hub.session(&chat).unwrap().composer_selection(), original);
    ui.click("model-picker");
    ui.click(("browse-level", 2usize));
    // Only Claude is configured on this hub, so Codex and Antigravity are omitted from the picker.
    ui.wait("the saved choice in the picker", |ui| {
        ui.label(("level-choice", 1usize)).is_some_and(|l| l.contains("Opus Max"))
    });
    ui.click("manage-models");
    ui.wait("the custom scale again", |ui| ui.on("restore-levels"));
    ui.click("restore-levels");
    ui.click("reset-levels");
    ui.wait("the recommended scale", |ui| ui.has("add-model") && !ui.has("restore-levels"));
    assert!(!ui.has(("model-actions", 3usize)));
    ui.press("escape");
    ui.wait("back to Agents", |ui| ui.has("accounts-connect"));
}

#[gpui_kit::test]
fn a_new_order_takes_effect_in_a_chat_when_the_level_is_chosen_again(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    hub.queue_turn(|mut turn| async move {
        turn.say("Checked");
    });
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the scale", |ui| ui.has(("current-model-level", 4usize)));
    ui.press("secondary-4");
    ui.wait("the first available model", |ui| ui.label("model-picker").as_deref() == Some("Fable Medium"));
    ui.click("model-picker");
    ui.click("manage-models");
    ui.wait("level 4 in Models", |ui| ui.has(("model-actions", 3usize)));
    ui.click(("model-actions", 3usize));
    ui.click_menu_item("Make default");
    ui.wait("the saved order", |ui| ui.label(("edit-level", 3usize)).as_deref() == Some("Level 4, Opus Extra high"));
    ui.click("settings-back");
    ui.wait("the existing choice", |ui| ui.label("model-picker").as_deref() == Some("Fable Medium"));
    ui.input("Check the change");
    ui.press("enter");
    ui.wait_idle_with("the next turn", |text| text.contains("Checked"));
    assert_eq!(hub.session(&chat).unwrap().model.as_str(), "fable");

    ui.open_new_workspace();
    ui.wait("the new default", |ui| ui.label("new-workspace-model").as_deref() == Some("Opus Extra high"));
    ui.press("escape");
    ui.wait("the unchanged chat", |ui| ui.label("model-picker").as_deref() == Some("Fable Medium"));
    ui.click(("current-model-level", 4usize));
    ui.wait("the new composer model", |ui| ui.label("model-picker").as_deref() == Some("Opus Extra high"));
    assert_eq!(hub.session(&chat).unwrap().composer_selection().model.as_str(), "opus");
}

#[gpui_kit::test]
fn a_saved_speed_takes_effect_on_the_next_pick_at_any_effort(cx: &mut TestAppContext) {
    let mut models = protocol::fixtures::claude_models();
    models.offered.iter_mut().find(|o| o.model.as_str() == "opus").unwrap().speeds = vec![Speed::Fast];
    let agent = test_hub::AgentOffer::static_models(protocol::fixtures::claude(), models);
    let hub = TestHub::builder().agent_offers(vec![agent]).build();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the scale", |ui| ui.has(("current-model-level", 4usize)));
    let catalog = client_core::ListWatch::new(ui.view().hub().client::<AgentCatalogClient>().current());
    let rev = || catalog.current().unwrap().unwrap().value.preferences.as_ref().unwrap().rev;
    let before = rev();
    ui.click("model-picker");
    ui.click("manage-models");
    ui.wait("speed settings", |ui| ui.on("manage-speeds"));
    ui.click("manage-speeds");
    ui.click("search-speeds");
    ui.input("opus");
    ui.click("usual-speed-0-1");
    ui.click("Faster only");
    // The composer goes by the catalog, which can come after the save's answer.
    ui.wait("the saved speed", |ui| ui.has("usual-speed-0-1") && rev() > before);
    ui.click("models-back");
    assert!(!ui.has("restore-levels"));
    ui.click("settings-back");
    ui.wait("the original speed", |ui| ui.label("model-picker").as_deref() == Some("Opus Extra high"));
    ui.press("secondary-2");
    // The label can change before the selection reply enables the next shortcut.
    ui.wait("fast at level 2", |ui| ui.label("model-picker").as_deref() == Some("Opus Medium Fast") && ui.on("send"));
    ui.press("secondary-3");
    ui.wait("fast at level 3", |ui| ui.label("model-picker").as_deref() == Some("Opus High Fast"));
}

#[gpui_kit::test]
fn the_narrow_editor_steps_back_from_a_level_without_closing_settings(cx: &mut TestAppContext) {
    use gpui_kit::{px, size};

    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the scale", |ui| ui.has(("current-model-level", 4usize)));
    ui.click("model-picker");
    ui.click("manage-models");
    ui.wait("the selected level", |ui| ui.on("add-model"));
    ui.cx.simulate_window_resize(ui.handle, size(px(480.0), px(820.0)));
    assert!(!ui.has("model-start"));
    ui.click("add-model");
    ui.input("opus");
    ui.press("escape");
    assert!(ui.has("cancel-assignment"));
    ui.press("escape");
    ui.wait("back at the chosen level", |ui| ui.has(("model-actions", 3usize)));
    ui.press("escape");
    ui.wait("all levels", |ui| ui.has("model-start") && !ui.has("add-model"));
    ui.click(("edit-level", 1usize));
    assert!(ui.has("add-model"));
    ui.click("models-back");
    assert!(ui.has("model-start"));
    ui.press("escape");
    ui.wait("Agents", |ui| ui.has("accounts-connect"));
}
