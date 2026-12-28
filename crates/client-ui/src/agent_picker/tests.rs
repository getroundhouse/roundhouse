use gpui_kit::component::v_flex;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Context, ElementId, Entity, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext,
    VisualTestContext, Window,
};
use protocol::capability::settings::{Effort, ModelCatalog};
use protocol::fixtures::{claude, offer};
use protocol::model::{AgentDescription, AgentKind, ModelName};

use super::{AgentPicker, ChatChoice};

struct Chat {
    agents: Vec<AgentDescription>,
    catalogs: Vec<Option<ModelCatalog>>,
    active: AgentKind,
    model: ModelName,
    effort: Effort,
    blocked: Option<String>,
    needs_login: Vec<AgentKind>,
}

impl Chat {
    fn new() -> Self {
        let offered = vec![
            offer("luna", "Luna", &[Effort::Low, Effort::High], Effort::Low),
            offer("sol", "Sol", &[Effort::Medium, Effort::High], Effort::Medium),
        ];
        let codex = AgentDescription { name: "Codex".to_owned(), kind: AgentKind::Codex, ..claude() };
        let third = AgentDescription { name: "Antigravity".to_owned(), kind: AgentKind::Antigravity, ..claude() };
        let claude_models = protocol::fixtures::claude_models();
        let codex_models = ModelCatalog { offered, default_model: None };
        Self {
            agents: vec![claude(), codex, third],
            catalogs: vec![Some(claude_models.clone()), Some(codex_models), Some(claude_models)],
            active: AgentKind::Claude,
            model: ModelName::named("opus"),
            effort: Effort::Xhigh,
            blocked: None,
            needs_login: vec![],
        }
    }

    fn current(&self) -> (&AgentDescription, Option<&ModelCatalog>) {
        let index = self.agents.iter().position(|agent| agent.kind == self.active).unwrap();
        (&self.agents[index], self.catalogs[index].as_ref())
    }

    fn choose(&mut self, choice: ChatChoice) {
        let settings = match choice {
            ChatChoice::Agent(agent) => {
                self.active = agent;
                let (desc, models) = self.current();
                desc.defaults(models)
            }
            ChatChoice::Setting(picked) => picked.change(self.current().1, &self.effort),
        };
        if let Some(model) = settings.model {
            self.model = model;
        }
        if let Some(effort) = settings.effort {
            self.effort = effort;
        }
    }
}

impl Render for Chat {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let (current, models) = self.current();
        let picker = AgentPicker::new(
            "picker",
            &self.agents,
            current.kind,
            models,
            &self.model,
            &self.effort,
            move |choice, _, cx| {
                this.update(cx, |chat, cx| {
                    chat.choose(choice);
                    cx.notify();
                })
                .unwrap();
            },
        )
        .availability(self.blocked.clone(), &self.needs_login);
        v_flex().size_full().justify_end().items_start().child(picker.popover(window, cx))
    }
}

fn press(id: impl Into<ElementId>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.click(id, cx));
    cx.run_until_parked();
}

fn open(chat: Chat, cx: &mut TestAppContext) -> &mut VisualTestContext {
    opened(chat, cx).1
}

fn opened(chat: Chat, cx: &mut TestAppContext) -> (Entity<Chat>, &mut VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
    let (view, cx) = cx.add_window_view(|window, cx| {
        look::Combination::give_the_apps_to(window, cx);
        chat
    });
    cx.run_until_parked();
    press("picker", cx);
    (view, cx)
}

#[gpui_kit::test]
fn the_panel_stays_open_as_each_choice_changes_the_next_column(cx: &mut TestAppContext) {
    let cx = open(Chat::new(), cx);
    press(("Agent", 1usize), cx);
    cx.update(|window, _| {
        assert_eq!(window.find(("Agent", 1usize)).selected(), Some(true));
        assert_eq!(window.find(("Model", 0usize)).label(), Some("Luna"));
        assert_eq!(window.find(("Effort", 0usize)).label(), Some("Low"));
        assert!(window.try_find(("Effort", 2usize)).is_none());
    });
    press(("Model", 1usize), cx);
    cx.update(|window, _| {
        assert_eq!(window.find(("Effort", 0usize)).label(), Some("Medium"));
        assert_eq!(window.find(("Effort", 0usize)).selected(), Some(true));
    });
    press(("Effort", 1usize), cx);
    cx.update(|window, cx| {
        assert_eq!(window.find(("Effort", 1usize)).selected(), Some(true));
        window.press("escape", cx);
    });
    cx.run_until_parked();
    cx.update(|window, _| assert!(window.try_find(("Model", 0usize)).is_none()));
}

#[gpui_kit::test]
fn a_turn_blocks_only_the_change_of_agent(cx: &mut TestAppContext) {
    let cx = open(Chat { blocked: Some("The agent is on a turn.".into()), ..Chat::new() }, cx);
    press(("Agent", 1usize), cx);
    press(("Model", 2usize), cx);
    press(("Effort", 0usize), cx);
    cx.update(|window, _| {
        assert_eq!(window.find(("Agent", 0usize)).selected(), Some(true));
        assert_eq!(window.find(("Model", 2usize)).selected(), Some(true));
        assert_eq!(window.find(("Effort", 0usize)).selected(), Some(true));
    });
}

#[gpui_kit::test]
fn an_agent_needing_a_login_does_not_block_the_others(cx: &mut TestAppContext) {
    let cx = open(Chat { needs_login: vec![AgentKind::Codex], ..Chat::new() }, cx);
    cx.update(|window, _| assert_eq!(window.find(("Agent", 1usize)).disabled(), Some(true)));
    press(("Agent", 2usize), cx);
    cx.update(|window, _| assert_eq!(window.find(("Agent", 2usize)).selected(), Some(true)));
}

#[gpui_kit::test]
fn only_the_long_list_scrolls_and_reopening_shows_the_model_chosen_at_the_end(cx: &mut TestAppContext) {
    use gpui_kit::{InputEvent as _, ScrollDelta, ScrollEvent, point, px};

    let offered = ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "last"]
        .map(|id| offer(id, id, &[Effort::Low, Effort::High], Effort::High))
        .to_vec();
    let mut chat = Chat { model: ModelName::named("first"), effort: Effort::High, ..Chat::new() };
    chat.catalogs[0] = Some(ModelCatalog { offered, default_model: None });
    let cx = open(chat, cx);
    let agent = ("Agent", 1usize);
    let effort = ("Effort", 1usize);
    let last = ("Model", 7usize);
    let (position, left, right) = cx.update(|window, _| {
        let sixth = window.find(("Model", 5usize));
        assert!(sixth.visible());
        assert!(!window.find(last).visible());
        (sixth.bounds().center(), window.find(agent).bounds(), window.find(effort).bounds())
    });
    cx.simulate_mouse_move(position, None, gpui_kit::Modifiers::default());
    cx.update(|window, cx| {
        let delta = ScrollDelta::Pixels(point(px(0.0), px(-200.0)));
        window.dispatch_event(ScrollEvent { position, delta, ..Default::default() }.to_platform_input(), cx);
    });
    cx.run_until_parked();
    cx.update(|window, _| {
        assert!(window.find(last).visible());
        assert_eq!(window.find(agent).bounds(), left);
        assert_eq!(window.find(effort).bounds(), right);
    });
    press(last, cx);
    cx.update(|window, cx| window.press("escape", cx));
    cx.run_until_parked();
    press("picker", cx);
    cx.update(|window, _| {
        assert!(window.find(last).visible());
        assert_eq!(window.find(last).selected(), Some(true));
    });
}

#[gpui_kit::test]
fn arrow_keys_skip_unavailable_agents_and_enter_applies_the_choice(cx: &mut TestAppContext) {
    let cx = open(Chat { needs_login: vec![AgentKind::Codex], ..Chat::new() }, cx);
    cx.update(|window, cx| {
        window.press("down", cx);
        window.press("down", cx);
        assert_eq!(window.find(("Agent", 2usize)).focused(), Some(true));
        assert_eq!(window.find(("Agent", 0usize)).selected(), Some(true));
        window.press("enter", cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(window.find(("Agent", 2usize)).selected(), Some(true));
        window.press("right", cx);
        assert_eq!(window.find(("Model", 1usize)).focused(), Some(true));
        window.press("right", cx);
        assert_eq!(window.find(("Effort", 3usize)).focused(), Some(true));
    });
}

#[gpui_kit::test]
fn a_turn_starting_with_the_picker_open_disables_the_focused_agent(cx: &mut TestAppContext) {
    let (chat, cx) = opened(Chat::new(), cx);
    cx.update(|window, cx| {
        window.press("down", cx);
        window.press("down", cx);
        assert_eq!(window.find(("Agent", 1usize)).focused(), Some(true));
        chat.update(cx, |chat, cx| {
            chat.blocked = Some("The agent is on a turn.".into());
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(window.find(("Agent", 1usize)).disabled(), Some(true));
        window.press("enter", cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(window.find(("Agent", 0usize)).selected(), Some(true));
        window.press("escape", cx);
    });
    cx.run_until_parked();
    cx.update(|window, _| assert!(window.try_find(("Agent", 0usize)).is_none()));
}

#[gpui_kit::test]
fn the_current_model_and_other_agents_are_available_while_models_load(cx: &mut TestAppContext) {
    let mut chat = Chat::new();
    chat.catalogs[0] = None;
    let cx = open(chat, cx);
    cx.update(|window, _| {
        assert_eq!(window.find(("Model", 0usize)).label(), Some("opus"));
        assert_eq!(window.find(("Model", 0usize)).selected(), Some(true));
    });
    press(("Agent", 1usize), cx);
    cx.update(|window, _| assert_eq!(window.find(("Model", 0usize)).label(), Some("Luna")));
}
