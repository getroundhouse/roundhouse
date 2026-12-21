use gpui_kit::TestAppContext;
use protocol::capability::settings::Speed;
use protocol::model::{ModelName, SessionStatus};
use test_hub::TestHub;

use crate::support::{one_chat, open_on_the_chat};

#[gpui_kit::test]
fn level_shortcuts_and_manual_choices_leave_the_prompt_ready_to_finish(cx: &mut TestAppContext) {
    use protocol::model_scale::ScaleLevelId;
    use protocol::prompt::SelectionOrigin;

    let mut models = protocol::fixtures::claude_models();
    models.offered.iter_mut().find(|o| o.model.as_str() == "haiku").unwrap().speeds = vec![Speed::Fast];
    let fable = models.offered.iter_mut().find(|o| o.model.as_str() == "fable").unwrap();
    fable.resolved_model = Some(ModelName::named("claude-fable-5-2"));
    let agent = test_hub::AgentOffer::static_models(protocol::fixtures::claude(), models);
    let hub = TestHub::builder().agent_offers(vec![agent]).build();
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
    ui.click(("level-choice", 3usize));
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
    assert!(ui.has(("model-level", 1usize)));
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
    let current = ("current-model-level", 4usize);
    ui.wait("the scale", |ui| ui.has(current));
    ui.allow_motion();
    let button = ui.bounds("model-picker");
    let closed = ui.bounds("level-track");
    assert_eq!(closed, ui.bounds(current));
    ui.hover(current);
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
