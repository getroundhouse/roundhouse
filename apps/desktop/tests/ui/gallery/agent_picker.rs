use std::sync::Arc;

use client_ui::AgentPicker;
use gpui_kit::component::v_flex;
use gpui_kit::{Context, IntoElement, ParentElement as _, PlatformTextSystem, Render, Styled as _, Window, px, size};
use look::{Space, Type, Typeset as _};
use protocol::capability::settings::Effort;
use protocol::model::{AgentKind, ModelName};
use spec_screens::{DESKTOP, report};

use super::headless;

pub(super) const NAMES: [&str; 3] = ["agent-picker-scrolled", "agent-picker-background", "agent-picker-no-effort"];

struct Sheet {
    kind: AgentKind,
    model: &'static str,
    effort: Effort,
    blocked: Option<&'static str>,
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let agents = agents::descriptions();
        let agent = agents.iter().find(|agent| agent.kind == self.kind).unwrap().clone();
        let models = match self.kind {
            AgentKind::Codex => {
                let mut catalog = desktop_scenes::fixtures::models();
                if self.effort == Effort::Unset {
                    let first = &mut catalog.offered[0];
                    first.label = "Model with a long display name".to_owned();
                    first.efforts.clear();
                    first.default_effort = None;
                }
                catalog
            }
            AgentKind::Claude => protocol::fixtures::claude_models(),
            AgentKind::Antigravity => desktop_scenes::fixtures::antigravity_models(),
            AgentKind::Unknown => protocol::capability::settings::ModelCatalog::default(),
        };
        let picker = AgentPicker::new(
            "model-picker",
            &agents,
            agent.kind,
            Some(&models),
            &ModelName::named(self.model),
            &self.effort,
            |_, _, _| {},
        )
        .availability(self.blocked.map(str::to_owned), &[])
        .popover(window, cx)
        .default_open(true);
        v_flex()
            .size_full()
            .bg(look::colors(cx).pane)
            .text_color(look::colors(cx).text)
            .typeset(Type::Body, window)
            .p(Space::Large)
            .items_start()
            .justify_between()
            .child(client_transcript::agent_change("Claude Code", &agent.name, window, cx))
            .child(picker)
    }
}

#[test]
fn a_long_catalog_background_work_and_a_model_without_effort_look_as_approved() {
    let text: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
    let cases = [
        Sheet { kind: AgentKind::Codex, model: "gpt-5.6-luna", effort: Effort::Medium, blocked: None },
        Sheet {
            kind: AgentKind::Antigravity,
            model: "gemini-4-hydrogen",
            effort: Effort::Xhigh,
            blocked: Some("Wait for background work to finish before switching agents."),
        },
        Sheet { kind: AgentKind::Codex, model: "gpt-6.1-sol", effort: Effort::Unset, blocked: None },
    ];
    let mut problems = Vec::new();
    for (name, sheet) in NAMES.into_iter().zip(cases) {
        let mut cx = headless::app(&text);
        let picture = headless::draw(&mut cx, size(px(480.0), px(368.0)), |_| sheet);
        problems.extend(DESKTOP.look_at(name, &picture));
    }
    report(&problems);
}
