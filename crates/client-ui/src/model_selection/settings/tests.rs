use std::sync::Arc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, Entity, IntoElement, Render, TestAppContext, Window, px};
use protocol::capability::settings::{Effort, ModelCatalog, Speed};
use protocol::client::agent_catalog::{AgentAvailability, AvailabilityStatus, Catalog, Choices as Offers, Entry};
use protocol::fixtures::{claude, claude_models, offer};
use protocol::model::{AgentDescription, AgentKind, ModelListKey, ModelName, ProviderName, Rev};
use protocol::model_scale::{ModelChoice, ModelPreferences, START_LEVEL, ScaleLevelId, recommended};

use super::super::{Choices, EmptyControl};
use super::changes::{reorder, restored, speed};
use super::editor::Length;
use super::{Assignment, Editor, Preview, SavePreferences};

fn preferences() -> ModelPreferences {
    ModelPreferences {
        custom: false,
        start_level_id: START_LEVEL,
        levels: recommended(),
        speeds: vec![],
        rev: Rev::default(),
    }
}

fn catalog() -> Catalog {
    Catalog {
        agents: vec![claude()],
        entries: vec![Entry {
            key: ModelListKey::Static { agent: AgentKind::Claude },
            choices: Offers::Ready(claude_models()),
        }],
        defaults: vec![],
        through: Rev::default(),
        preferences: Some(preferences()),
        availability: None,
    }
}

#[test]
fn settings_search_lists_the_alias_and_versions_from_both_machines() {
    let mut data = catalog();
    data.entries.clear();
    for (provider, version, effort) in
        [("first", "claude-opus-5-5", Effort::Medium), ("second", "claude-opus-5-6", Effort::High)]
    {
        let mut model = offer("opus", "Opus", std::slice::from_ref(&effort), effort.clone());
        model.resolved_model = Some(ModelName::named(version));
        let key = ModelListKey::Preflight {
            agent: AgentKind::Claude,
            provider: ProviderName::from(provider),
            account: None,
            cli_version: None,
        };
        data.entries
            .push(Entry { key, choices: Offers::Ready(ModelCatalog { offered: vec![model], default_model: None }) });
    }
    let choices = Choices::for_settings(Arc::new(data));
    let labels: Vec<_> = choices.search("opus", None).iter().map(|row| row.offer.label_for(row.model)).collect();
    assert_eq!(labels, ["Opus", "Opus 5.5", "Opus 5.6"]);
}

#[test]
fn moving_a_default_shows_its_successor_and_cannot_leave_an_empty_level() {
    let names = Choices::for_settings(Arc::new(catalog()));
    let mut prefs = preferences();
    let first = prefs.levels[3].choices[0].clone();
    let add = Assignment::Add(2);
    let plan = add.plan(&prefs, &first, &names);
    assert!(plan.allowed);
    assert!(plan.note.contains("Opus High"));
    add.apply(&mut prefs, first.clone());
    assert!(prefs.valid());
    assert_eq!(prefs.levels[2].choices.last(), Some(&first));
    assert!(!add.plan(&prefs, &first, &names).allowed);
    prefs.levels[3].choices.truncate(1);
    assert!(!add.plan(&prefs, &prefs.levels[3].choices[0], &names).allowed);
}

#[test]
fn the_starting_group_follows_inserts_and_moves_and_needs_a_replacement_on_removal() {
    let mut prefs = preferences();
    let start = prefs.start_level_id;
    let insert =
        Length { index: 3, removing: false, choice: Some(prefs.levels[2].choices[1].clone()), start: Some(start) };
    prefs = insert.after(&prefs);
    assert!(prefs.valid() && prefs.custom);
    assert_eq!(prefs.levels[4].id, prefs.start_level_id);
    reorder(&mut prefs.levels, 4, 1);
    assert_eq!(prefs.levels[1].id, prefs.start_level_id);
    let mut remove = Length { index: 1, removing: true, choice: None, start: None };
    assert!(!remove.after(&prefs).valid());
    remove.start = Some(prefs.levels[2].id);
    let updated = remove.after(&prefs);
    assert!(updated.valid());
    assert_eq!(updated.start_level_id, updated.levels[1].id);
}

#[test]
fn restore_keeps_speeds_and_an_existing_start_and_resets_a_custom_only_start() {
    let mut prefs = preferences();
    speed(&mut prefs, AgentKind::Claude, ModelName::named("opus"), Speed::Fast);
    assert!(!prefs.custom);
    prefs.custom = true;
    let extra = prefs.levels[0].choices[1].clone();
    let id = Assignment::New(1).apply(&mut prefs, extra);
    prefs.start_level_id = ScaleLevelId(3);
    assert_eq!(restored(&prefs).start_level_id, ScaleLevelId(3));
    prefs.start_level_id = id;
    let reset = restored(&prefs);
    assert_eq!(reset.start_level_id, START_LEVEL);
    assert_eq!(reset.speeds, prefs.speeds);
    assert!(reset.valid() && !reset.custom);
}

#[test]
fn a_level_shows_connected_agents_choices_and_the_others_keep_their_places() {
    let mut data = catalog();
    data.agents.push(AgentDescription { kind: AgentKind::Codex, name: "Codex".into(), ..claude() });
    data.availability = Some(vec![AgentAvailability {
        agent: AgentKind::Claude,
        provider: ProviderName::from(ProviderName::LOCAL),
        status: AvailabilityStatus::Available,
    }]);
    let names = Choices::for_settings(Arc::new(data));
    let choice = |agent, model| ModelChoice { agent, model: ModelName::named(model), effort: Effort::High };
    let [sol, astra] = ["sol", "astra"].map(|model| choice(AgentKind::Codex, model));
    let [opus, sonnet] = ["opus", "sonnet"].map(|model| choice(AgentKind::Claude, model));
    let mut prefs = preferences();
    prefs.levels.truncate(2);
    prefs.levels[0].choices = vec![sol.clone(), opus.clone(), astra.clone(), sonnet.clone()];
    prefs.levels[1].choices = vec![sol.clone()];

    assert_eq!(names.shown(&prefs.levels[0]).collect::<Vec<_>>(), [1, 3]);
    assert_eq!(names.default_at(&prefs.levels[0]), Some(&opus));
    assert_eq!(names.default_at(&prefs.levels[1]), None);
    let add = Assignment::Add(1);
    assert!(add.plan(&prefs, &opus, &names).note.contains("Sonnet High will become the default at level 1"));
    assert!(add.plan(&prefs, &sonnet, &names).note.contains("Moves from level 1"));
    add.apply(&mut prefs, opus);
    assert_eq!(prefs.levels[0].choices, [sol.clone(), astra, sonnet.clone()]);
    assert!(!add.plan(&prefs, &sonnet, &names).allowed, "the level would show nothing");
}

struct Form {
    editor: Entity<Editor>,
    saved: Vec<ModelPreferences>,
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.editor.clone()
    }
}

#[gpui_kit::test]
fn choosing_a_start_does_not_move_the_editor_and_only_saving_a_level_customizes_it(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
    cx.update(|cx| super::super::bind_picker_keys("Composer > Input", cx));
    let (form, cx) = cx.add_window_view(|w, cx| {
        look::Combination::give_the_apps_to(w, cx);
        let editor =
            Editor::open(Arc::new(catalog()), Preview::default(), Some(START_LEVEL), px(816.0), w, cx).unwrap();
        cx.subscribe(&editor, |t: &mut Form, e, SavePreferences(prefs), cx| {
            let mut next = prefs.clone();
            next.rev = Rev::new(next.rev.get() + 1);
            t.saved.push(next.clone());
            e.update(cx, |t, cx| {
                t.saved(Ok(next.rev), cx);
                let data = Catalog { preferences: Some(next), ..catalog() };
                t.update(Arc::new(data), Preview::default(), t.width, cx);
            });
        })
        .detach();
        Form { editor, saved: vec![] }
    });
    cx.run_until_parked();
    cx.update(|w, cx| w.click("model-start", cx));
    cx.run_until_parked();
    cx.update(|w, cx| w.click(("start-at-level", 1usize), cx));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let t = form.read(cx);
        assert_eq!(t.saved.len(), 1);
        assert!(!t.saved[0].custom);
        assert_eq!(t.saved[0].start_level_id, ScaleLevelId(2));
        assert_eq!(t.editor.read(cx).selected, START_LEVEL);
    });
    cx.update(|w, cx| w.click("add-model", cx));
    cx.run_until_parked();
    cx.simulate_input("opus max");
    cx.run_until_parked();
    cx.update(|w, cx| w.press("enter", cx));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let t = form.read(cx);
        assert_eq!(t.saved.len(), 2);
        assert!(t.saved[1].custom);
        let last = t.saved[1].levels[3].choices.last().unwrap();
        assert_eq!(last.model.as_str(), "opus");
        assert_eq!(last.effort, Effort::Max);
    });
}

#[gpui_kit::test]
fn a_new_level_is_selected_when_its_save_and_the_matching_catalog_have_both_arrived(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
    let cx = cx.add_empty_window();
    cx.update(|w, cx| look::Combination::give_the_apps_to(w, cx));
    for (reply_first, published) in [(false, 2), (true, 2), (false, 3), (true, 3), (false, 0), (true, 0)] {
        cx.update(|w, cx| {
            let original = ModelPreferences { rev: Rev::new(1), ..preferences() };
            let initial = Catalog { preferences: Some(original.clone()), ..catalog() };
            let editor = Editor::open(Arc::new(initial), Preview::default(), None, px(816.0), w, cx).unwrap();
            editor.update(cx, |t, cx| {
                let mut next = t.prefs.clone();
                let choice = next.levels[0].choices[1].clone();
                let id = Assignment::New(1).apply(&mut next, choice);
                next.custom = true;
                t.select_after_save = Some(id);
                t.save(next.clone(), cx);
                if reply_first {
                    t.saved(Ok(Rev::new(2)), cx);
                    assert_eq!(t.prefs, original);
                    assert!(t.saving());
                }
                next.rev = Rev::new(published);
                let data = Catalog { preferences: Some(next.clone()), ..catalog() };
                t.update(Arc::new(data), Preview::default(), t.width, cx);
                if !reply_first {
                    assert_eq!(t.selected, START_LEVEL);
                    assert!(t.saving());
                    t.saved(Ok(Rev::new(2)), cx);
                }
                assert_eq!(t.prefs, next);
                assert_eq!(t.selected, if published == 2 { id } else { START_LEVEL });
                assert!(!t.saving());
            });
        });
    }
}

#[gpui_kit::test]
fn model_refreshes_keep_search_but_an_edit_on_another_device_ends_the_assignment(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
    let (form, cx) = cx.add_window_view(|w, cx| {
        look::Combination::give_the_apps_to(w, cx);
        let editor = Editor::open(Arc::new(catalog()), Preview::default(), None, px(816.0), w, cx).unwrap();
        Form { editor, saved: vec![] }
    });
    cx.run_until_parked();
    cx.update(|w, cx| w.click("add-model", cx));
    cx.run_until_parked();
    cx.simulate_input("opus max");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let editor = form.read(cx).editor.clone();
        let mut data = catalog();
        let mut models = claude_models();
        models.offered.retain(|o| o.model.as_str() != "opus");
        data.entries[0].choices = Offers::Ready(models);
        editor.update(cx, |t, cx| t.update(Arc::new(data.clone()), Preview::default(), px(396.0), cx));
        let super::Page::Assign(picker, _) = &editor.read(cx).page else { panic!("expected search") };
        assert_eq!(picker.read(cx).width, px(396.0));
        assert_eq!(picker.read(cx).query, "opus max");
        assert!(picker.read(cx).preview.is_none());
        let prefs = data.preferences.as_mut().unwrap();
        prefs.rev = Rev::new(1);
        prefs.levels[3].choices.reverse();
        editor.update(cx, |t, cx| t.update(Arc::new(data), Preview::default(), px(396.0), cx));
        assert!(matches!(editor.read(cx).page, super::Page::Detail));
        assert!(editor.read(cx).error.is_some());
    });
}

#[test]
fn settings_choices_hide_unconfigured_agents_while_keeping_saved_agent_names() {
    let local = ProviderName::from(ProviderName::LOCAL);
    let codex = AgentDescription { kind: AgentKind::Codex, name: "Codex".into(), ..claude() };
    let mut data = catalog();
    data.agents.push(codex);
    let row = |agent, status| AgentAvailability { agent, provider: local.clone(), status };

    data.availability = Some(vec![
        row(AgentKind::Claude, AvailabilityStatus::Available),
        row(AgentKind::Codex, AvailabilityStatus::Unconfigured),
    ]);
    let choices = Choices::for_settings(Arc::new(data.clone()));
    assert_eq!(choices.agents.iter().map(|s| s.kind).collect::<Vec<_>>(), [AgentKind::Claude]);
    assert_eq!(choices.name(AgentKind::Codex), "Codex");
    assert_eq!(choices.empty_state(), EmptyControl::Choose);

    data.availability = Some(vec![
        row(AgentKind::Claude, AvailabilityStatus::Checking),
        row(AgentKind::Codex, AvailabilityStatus::Unconfigured),
    ]);
    let checking = Choices::for_settings(Arc::new(data.clone()));
    assert!(checking.agents.is_empty());
    assert_eq!(checking.empty_state(), EmptyControl::Loading);

    data.availability = Some(vec![
        row(AgentKind::Claude, AvailabilityStatus::Unconfigured),
        row(AgentKind::Codex, AvailabilityStatus::Unconfigured),
    ]);
    let none = Choices::for_settings(Arc::new(data));
    assert!(none.agents.is_empty());
    assert_eq!(none.empty_state(), EmptyControl::NoAgents);
}
