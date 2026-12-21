use std::sync::Arc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, px};
use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::client::agent_catalog::{AgentAvailability, AvailabilityStatus, Catalog, Choices as Offered, Entry};
use protocol::fixtures::{claude_models, offer};
use protocol::model::{AgentKind, ModelListKey, ModelName, ProviderName, Rev};
use protocol::model_scale::{ModelChoice, ModelPreferences, ScaleLevel, ScaleLevelId};

use super::{Choices, EmptyControl, Picker, Target};

fn two_agent_catalog(availability: Vec<AgentAvailability>) -> Arc<Catalog> {
    let codex_models =
        ModelCatalog { offered: vec![offer("sol", "Sol", &[Effort::High], Effort::High)], default_model: None };
    let mut codex = protocol::fixtures::claude();
    codex.kind = AgentKind::Codex;
    codex.name = "Codex".into();
    let prefs = ModelPreferences {
        custom: true,
        rev: Rev::default(),
        start_level_id: ScaleLevelId(2),
        levels: vec![
            ScaleLevel {
                id: ScaleLevelId(1),
                choices: vec![ModelChoice {
                    agent: AgentKind::Codex,
                    model: ModelName::named("sol"),
                    effort: Effort::High,
                }],
            },
            ScaleLevel {
                id: ScaleLevelId(2),
                choices: vec![
                    ModelChoice { agent: AgentKind::Codex, model: ModelName::named("sol"), effort: Effort::High },
                    ModelChoice { agent: AgentKind::Claude, model: ModelName::named("opus"), effort: Effort::High },
                ],
            },
            ScaleLevel {
                id: ScaleLevelId(3),
                choices: vec![ModelChoice {
                    agent: AgentKind::Claude,
                    model: ModelName::named("sonnet"),
                    effort: Effort::High,
                }],
            },
        ],
        speeds: vec![],
    };
    Arc::new(Catalog {
        through: Rev::default(),
        agents: vec![codex, protocol::fixtures::claude()],
        entries: vec![
            Entry { key: ModelListKey::Static { agent: AgentKind::Codex }, choices: Offered::Ready(codex_models) },
            Entry { key: ModelListKey::Static { agent: AgentKind::Claude }, choices: Offered::Ready(claude_models()) },
        ],
        preferences: Some(prefs),
        defaults: vec![],
        availability: Some(availability),
    })
}

fn status(agent: AgentKind, status: AvailabilityStatus) -> AgentAvailability {
    AgentAvailability { agent, provider: ProviderName::from(ProviderName::LOCAL), status }
}

#[gpui_kit::test]
fn unconfigured_agents_are_omitted_from_levels_navigation_and_search(cx: &mut TestAppContext) {
    let provider = ProviderName::from(ProviderName::LOCAL);
    let catalog = two_agent_catalog(vec![
        status(AgentKind::Codex, AvailabilityStatus::Unconfigured),
        status(AgentKind::Claude, AvailabilityStatus::Available),
    ]);
    let choices = Choices::new(catalog, &provider, None, None, |_| true);
    assert_eq!(choices.empty_state(), EmptyControl::Choose);
    assert!(choices.search("sol", None).is_empty());
    assert_eq!(choices.visible_levels(), [1, 2]);
    assert_eq!(choices.level_choices(1).len(), 1);
    assert_eq!(choices.level_choices(1)[0].agent, AgentKind::Claude);

    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
    let (_, cx) = cx.add_window_view(move |window, cx| {
        look::Combination::give_the_apps_to(window, cx);
        let p = Picker::new(choices, Target::Workspace, px(648.0), window, cx, |_, _, _| {});
        p.focus(window, cx);
        p
    });
    cx.run_until_parked();
    cx.update(|w, cx| w.click("picker-levels", cx));
    cx.run_until_parked();
    cx.update(|w, _| {
        assert!(w.try_find(("browse-level", 1usize)).is_none(), "Codex-only level is hidden");
        assert!(w.try_find(("browse-level", 2usize)).is_some());
        assert_eq!(w.find(("level-choice", 0usize)).label(), Some("Opus High · Claude Code"));
        assert!(w.try_find(("level-choice", 1usize)).is_none());
    });
    cx.update(|w, cx| w.press("right", cx));
    cx.run_until_parked();
    cx.update(|w, _| assert_eq!(w.find(("level-choice", 0usize)).label(), Some("Sonnet High · Claude Code")));
}

#[gpui_kit::test]
fn checking_and_zero_configured_states_render_explicit_picker_and_control_states(cx: &mut TestAppContext) {
    let provider = ProviderName::from(ProviderName::LOCAL);
    let checking_catalog = two_agent_catalog(vec![
        status(AgentKind::Codex, AvailabilityStatus::Checking),
        status(AgentKind::Claude, AvailabilityStatus::Unconfigured),
    ]);
    let checking = Choices::new(checking_catalog, &provider, None, None, |_| true);
    assert_eq!(checking.empty_state(), EmptyControl::Loading);
    let control = checking.control(Target::Workspace, false);
    assert!(control.empty == EmptyControl::Loading && control.available.is_empty());

    let empty_catalog = two_agent_catalog(vec![
        status(AgentKind::Codex, AvailabilityStatus::Unconfigured),
        status(AgentKind::Claude, AvailabilityStatus::Unconfigured),
    ]);
    let empty = Choices::new(empty_catalog, &provider, None, None, |_| true);
    assert_eq!(empty.empty_state(), EmptyControl::NoAgents);
    let control = empty.control(Target::Workspace, false);
    assert!(control.empty == EmptyControl::NoAgents && control.available.is_empty());

    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
    let (picker, cx) = cx.add_window_view(move |window, cx| {
        look::Combination::give_the_apps_to(window, cx);
        Picker::new(checking, Target::Workspace, px(648.0), window, cx, |_, _, _| {})
    });
    cx.run_until_parked();
    cx.update(|w, _| {
        assert!(w.try_find("picker-levels").is_none());
        assert_eq!(w.find("agent-model-status").label(), Some("Loading models…"));
    });
    cx.update(|_, cx| picker.update(cx, |p, cx| p.update(empty, px(648.0), None, cx)));
    cx.run_until_parked();
    cx.update(|w, _| {
        assert_eq!(w.find("agent-model-status").label(), Some("No agents configured. Connect an account in Settings."));
    });
}
