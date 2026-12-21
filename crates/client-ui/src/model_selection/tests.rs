use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::InputState;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Styled as _, TestAppContext, VisualTestContext, Window, div, px,
};
use protocol::capability::settings::{Effort, ModelCatalog, Speed};
use protocol::client::agent_catalog::{Catalog, Choices as Offered, Entry};
use protocol::fixtures::{claude_models, offer};
use protocol::model::{AgentKind, ModelListKey, ModelName, ProviderName};
use protocol::model_scale::{ModelChoice, ModelPreferences, ScaleLevel, ScaleLevelId};
use protocol::prompt::ModelSelection;

use super::{Choices, ChooseModel, Decision, Picker, Target};

fn choices() -> Choices {
    with_models(|_, _| {})
}

fn with_models(edit: impl FnOnce(&mut ModelCatalog, &mut ModelCatalog)) -> Choices {
    let codex = AgentKind::Codex;
    let claude = AgentKind::Claude;
    let sol = ModelName::named("sol");
    let opus = ModelName::named("opus");
    let mut model = offer("sol", "Sol", &[Effort::Low, Effort::High], Effort::Low);
    model.speeds.push(Speed::Fast);
    let mut codex_models = ModelCatalog { offered: vec![model], default_model: None };
    let mut claude_models = claude_models();
    edit(&mut codex_models, &mut claude_models);
    let entry = |agent, models| Entry { key: ModelListKey::Static { agent }, choices: Offered::Ready(models) };
    let mut agent = protocol::fixtures::claude();
    agent.kind = codex;
    agent.name = "Codex".into();
    let level = ScaleLevel {
        id: ScaleLevelId(81),
        choices: vec![
            ModelChoice { agent: codex, model: sol.clone(), effort: Effort::High },
            ModelChoice { agent: claude, model: opus, effort: Effort::High },
            ModelChoice { agent: claude, model: ModelName::named("sonnet"), effort: Effort::High },
            ModelChoice { agent: claude, model: ModelName::named("sonnet"), effort: Effort::Medium },
            ModelChoice { agent: claude, model: ModelName::named("fable"), effort: Effort::Medium },
            ModelChoice { agent: claude, model: ModelName::named("haiku"), effort: Effort::Low },
        ],
    };
    let prefs = ModelPreferences {
        custom: true,
        rev: protocol::model::Rev::default(),
        start_level_id: level.id,
        levels: vec![level],
        speeds: vec![],
    };
    let current = ModelSelection { agent: codex, model: sol, effort: Effort::High, speed: Speed::Fast };
    let catalog = Catalog {
        through: protocol::model::Rev::default(),
        agents: vec![agent, protocol::fixtures::claude()],
        entries: vec![entry(codex, codex_models), entry(claude, claude_models)],
        preferences: Some(prefs),
        defaults: vec![],
        availability: None,
    };
    Choices::new(Arc::new(catalog), &ProviderName::from(ProviderName::LOCAL), None, Some(current), |_| true)
}

#[test]
fn a_number_is_a_position_and_only_its_first_available_choice_follows_the_level() {
    let mut choices = choices();
    let current = choices.current.as_ref().unwrap();
    assert_eq!(choices.label(current).number, Some(1));
    assert_eq!(choices.label(current).speed.as_deref(), Some("Fast"));
    let sol = choices.at(0).unwrap();
    assert_eq!(sol.level_id, Some(ScaleLevelId(81)));
    assert_eq!(sol.selection.speed, Speed::Standard);
    let other = choices.alternative(0, &choices.levels()[0].choices[1]).unwrap();
    assert_eq!(other.level_id, None);
    assert_eq!(choices.label(&other.selection).number, Some(1));
    choices.agents.remove(0);
    assert_eq!(choices.at(0).unwrap().selection, other.selection);
    choices.agents.clear();
    assert!(choices.at(0).is_none());
}

#[test]
fn an_effort_in_the_query_takes_priority_over_the_current_level_in_any_word_order() {
    let choices = choices();
    for text in ["max OPUS claude", "Claude Code max opus", "opus max"] {
        let rows = choices.search(text, None);
        assert_eq!(rows.len(), 1);
        let preview = rows[0].preview(&choices);
        assert_eq!(preview.effort, Effort::Max);
        assert_eq!(choices.level_index(&preview), None);
    }
    assert_eq!(choices.search("opus", None)[0].preview(&choices).effort, Effort::High);
    assert_eq!(choices.search("extra opus high", None)[0].preview(&choices).effort, Effort::Xhigh);
    assert!(choices.search("opus", Some(AgentKind::Codex)).is_empty());
    assert!(choices.search("opus ultra", None).is_empty());
    assert_eq!(choices.search("sol low", None)[0].preview(&choices).speed, Speed::Fast);

    let choices = with_models(|codex, _| {
        codex.offered.push(offer("sol-pro", "Sol Pro", &[Effort::High, Effort::Medium], Effort::Medium));
    });
    let rows = choices.search("sol pro", None);
    assert_eq!(rows[0].preview(&choices).effort, Effort::Medium);
}

#[test]
fn a_large_catalog_keeps_the_last_result_and_does_not_duplicate_an_explicit_pin() {
    let pin = ModelName::named("claude-opus-5-5");
    let alias = |models: &mut ModelCatalog| {
        let opus = models.offered.iter_mut().find(|m| m.model.as_str() == "opus").unwrap();
        opus.resolved_model = Some(pin.clone());
        opus.label = "Opus 5.5".into();
    };
    let choices = with_models(|_, claude| alias(claude));
    assert_eq!(choices.search("opus", None).len(), 2);
    assert_eq!(choices.search("opus-5-5", None)[0].preview(&choices).model, pin);
    let exact = choices.search("5.5 opus", None)[0].preview(&choices);
    assert_eq!(exact.model, pin);
    assert_eq!(choices.label(&exact).model, "Opus 5.5");
    let follows = choices.search("opus", None)[0].preview(&choices);
    assert_eq!(follows.model.as_str(), "opus");
    assert_eq!(choices.label(&follows).model, "Opus");
    let resolved = choices.models(follows.agent).unwrap();
    assert_eq!(
        super::choices::model_tip(&follows.model, resolved, "Claude Code", None).as_deref(),
        Some("Currently Opus 5.5. Follows the version configured in Claude Code.")
    );
    assert_eq!(choices.search("5.5", None).len(), 1);
    let choices = with_models(|_, claude| {
        alias(claude);
        let models = &mut claude.offered;
        models.push(offer("claude-opus-5-5", "Opus 5.5", &[Effort::High], Effort::High));
        for n in 1..=200 {
            let mut entry = offer("row", &format!("Entry {n}"), &[], Effort::Unset);
            entry.model = ModelName::try_from(format!("entry-{n}")).unwrap();
            models.push(entry);
        }
    });
    assert_eq!(choices.search("opus", None).len(), 2);
    let rows = choices.search("entry 200", None);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].preview(&choices).effort, Effort::Unset);
    assert!(choices.search("entry high", None).is_empty());
}

fn open(cx: &mut TestAppContext, changes: Rc<RefCell<Vec<Decision>>>) -> (Entity<Picker>, &mut VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
    cx.update(|cx| super::bind_picker_keys("Composer > Input", cx));
    let (picker, cx) = cx.add_window_view(move |window, cx| {
        look::Combination::give_the_apps_to(window, cx);
        let p = Picker::new(choices(), Target::Workspace, px(448.0), window, cx, move |d, _, _| {
            changes.borrow_mut().push(d);
        });
        p.focus(window, cx);
        p
    });
    cx.run_until_parked();
    (picker, cx)
}

#[gpui_kit::test]
fn return_applies_the_highlighted_alternative_and_search_can_be_cleared_before_dismissal(cx: &mut TestAppContext) {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = open(cx, changes.clone());
    cx.update(|w, cx| w.press("down", cx));
    cx.run_until_parked();
    assert!(changes.borrow().is_empty());
    cx.update(|w, cx| w.press("enter", cx));
    cx.run_until_parked();
    let Decision::Apply(pick) = changes.borrow_mut().pop().unwrap() else { panic!() };
    assert_eq!(pick.selection.model.as_str(), "opus");
    assert_eq!(pick.level_id, None);
    cx.simulate_input("max claude opus");
    cx.run_until_parked();
    cx.update(|w, _| assert_eq!(w.find(("model-match", 0usize)).label(), Some("Opus")));
    cx.update(|w, cx| w.press("tab", cx));
    cx.run_until_parked();
    cx.update(|w, cx| w.press("escape", cx));
    cx.run_until_parked();
    assert!(changes.borrow().is_empty());
    cx.update(|w, _| assert!(w.try_find(("browse-level", 1usize)).is_some()));
    cx.update(|w, cx| w.press("escape", cx));
    cx.run_until_parked();
    assert!(matches!(changes.borrow().as_slice(), [Decision::Cancel]));
}

#[gpui_kit::test]
fn stepping_through_a_long_level_keeps_the_highlight_visible_without_changing_the_composer(cx: &mut TestAppContext) {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = open(cx, changes.clone());
    for (key, index) in [("down", 5usize), ("up", 0usize)] {
        cx.update(|w, _| assert!(!w.try_find(("level-choice", index)).is_some_and(|row| row.visible())));
        for _ in 0..5 {
            cx.update(|w, cx| w.press(key, cx));
            cx.run_until_parked();
        }
        cx.update(|w, _| assert!(w.find(("level-choice", index)).visible()));
    }
    assert!(changes.borrow().is_empty());
}

#[gpui_kit::test]
fn editing_an_effort_and_speed_is_tentative_until_applied(cx: &mut TestAppContext) {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = open(cx, changes.clone());
    cx.update(|w, cx| w.click("picker-models", cx));
    cx.run_until_parked();
    for key in ["tab", "up", "tab", "up"] {
        cx.update(|w, cx| w.press(key, cx));
        cx.run_until_parked();
    }
    assert!(changes.borrow().is_empty());
    cx.update(|w, cx| w.click("apply-model", cx));
    cx.run_until_parked();
    let Decision::Apply(pick) = changes.borrow_mut().pop().unwrap() else { panic!() };
    assert_eq!(pick.selection.effort, Effort::Low);
    assert_eq!(pick.selection.speed, Speed::Standard);
    assert_eq!(pick.level_id, None);
}

struct Draft {
    text: Entity<InputState>,
    choices: Choices,
    picker: Option<Entity<Picker>>,
}

impl Draft {
    fn choose(&mut self, action: &ChooseModel, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            ChooseModel::Search => {
                let draft = cx.weak_entity();
                self.picker = Some(cx.new(|cx| {
                    Picker::new(self.choices.clone(), Target::Workspace, px(448.0), window, cx, move |d, w, cx| {
                        draft
                            .update(cx, |t, cx| {
                                if let Decision::Apply(pick) = d {
                                    t.choices.current = Some(pick.selection);
                                }
                                t.picker = None;
                                t.text.focus_handle(cx).focus(w, cx);
                                cx.notify();
                            })
                            .unwrap();
                    })
                }));
            }
            ChooseModel::At(_) | ChooseModel::Lower | ChooseModel::Higher => {
                if let Some(pick) = self.choices.level_pick(action) {
                    self.choices.current = Some(pick.selection);
                }
            }
        }
        cx.notify();
    }
}

impl Render for Draft {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .w(px(448.0))
            .key_context("Composer")
            .on_action(cx.listener(Self::choose))
            .child(look::field("prompt", &self.text, look::FieldKind::Boxed, look::ControlSize::Regular))
            .children(self.picker.as_ref().map(|p| Picker::popup(p, cx)))
    }
}

#[gpui_kit::test]
fn the_picker_restores_the_draft_and_its_shortcuts_after_return_and_escape(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
    cx.update(|cx| super::bind_picker_keys("Composer > Input", cx));
    let (draft, cx) = cx.add_window_view(|window, cx| {
        look::Combination::give_the_apps_to(window, cx);
        let text = cx.new(|cx| InputState::new(window, cx));
        text.focus_handle(cx).focus(window, cx);
        Draft { text, choices: choices(), picker: None }
    });
    cx.run_until_parked();
    cx.simulate_input("before");
    cx.update(|w, cx| w.press("secondary-j", cx));
    cx.run_until_parked();
    cx.simulate_input("opus max");
    cx.run_until_parked();
    cx.update(|w, cx| w.press("enter", cx));
    cx.run_until_parked();

    cx.update(|_, cx| {
        let state = draft.read(cx);
        assert!(state.picker.is_none());
        assert_eq!(state.choices.current.as_ref().unwrap().effort, Effort::Max);
    });
    cx.simulate_input(" and");
    cx.update(|w, cx| w.press("secondary-j", cx));
    cx.run_until_parked();
    cx.update(|w, _| assert!(w.try_find("filter-agents").is_some()));
    cx.update(|w, cx| w.click("filter-agents", cx));
    cx.run_until_parked();
    cx.update(|w, cx| w.press("escape", cx));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(draft.read(cx).picker.is_some()));
    cx.update(|w, cx| w.press("escape", cx));
    cx.run_until_parked();
    cx.update(|w, cx| w.press("secondary-1", cx));
    cx.simulate_input(" after");

    cx.update(|_, cx| {
        let state = draft.read(cx);
        assert!(state.picker.is_none());
        assert_eq!(state.choices.current.as_ref().unwrap().model.as_str(), "sol");
        assert_eq!(state.text.read(cx).value().as_ref(), "before and after");
    });
}

#[gpui_kit::test]
fn refresh_keeps_a_supported_edit_and_drops_an_unavailable_search_result(cx: &mut TestAppContext) {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let (picker, cx) = open(cx, changes.clone());
    cx.simulate_input("sol");
    cx.run_until_parked();
    cx.update(|w, cx| w.click(("model-effort", 0usize), cx));
    cx.run_until_parked();

    let mut catalog = choices();
    catalog.agents.pop();
    cx.update(|_, cx| picker.update(cx, |t, cx| t.update(catalog.clone(), px(448.0), None, cx)));
    cx.run_until_parked();
    cx.update(|w, cx| w.press("enter", cx));
    cx.run_until_parked();
    let Decision::Apply(pick) = changes.borrow_mut().pop().unwrap() else { panic!() };
    assert_eq!(pick.selection.effort, Effort::Low);

    catalog.agents.clear();
    cx.update(|_, cx| picker.update(cx, |t, cx| t.update(catalog, px(448.0), None, cx)));
    cx.run_until_parked();
    cx.update(|w, cx| w.press("enter", cx));
    cx.run_until_parked();
    assert!(changes.borrow().is_empty());
    cx.update(|w, _| assert!(w.try_find("retry-model-search").is_some()));
}

#[gpui_kit::test]
fn searching_and_stepping_keep_the_highlighted_effort_in_view(cx: &mut TestAppContext) {
    let (picker, cx) = open(cx, Rc::default());
    let catalog = with_models(|codex, _| {
        codex.offered.push(offer("terra", "Terra", &Effort::ALL, Effort::Low));
    });
    cx.update(|_, cx| picker.update(cx, |p, cx| p.update(catalog, px(448.0), None, cx)));
    cx.simulate_input("terra ultra");
    cx.run_until_parked();
    cx.update(|w, _| assert!(w.find(("model-effort", 5usize)).visible()));
    for key in ["tab", "up", "up", "up", "up", "up"] {
        cx.update(|w, cx| w.press(key, cx));
        cx.run_until_parked();
    }
    cx.update(|w, _| assert!(w.find(("model-effort", 0usize)).visible()));
}
