#![cfg(test)]

use std::sync::Arc;

use client_ui::model_selection::{Choices, Picker, Target};
use gpui_kit::component::v_flex;
use gpui_kit::{
    AppContext as _, Context, IntoElement, ParentElement as _, PlatformTextSystem, Render, Styled as _, Window, px,
    size,
};
use look::{Space, Type, Typeset as _};
use protocol::capability::settings::{Effort, ModelCatalog, Speed};
use protocol::client::agent_catalog::{Catalog, Choices as Offered, Entry};
use protocol::fixtures::offer;
use protocol::model::{AgentKind, ModelListKey, ModelName, ProviderName};
use protocol::model_scale::{ModelChoice, ModelPreferences, ScaleLevel, ScaleLevelId};
use protocol::prompt::ModelSelection;
use spec_screens::{DESKTOP, report};

use super::headless;

pub(super) const NAMES: [&str; 9] = [
    "composer-levels",
    "composer-levels-unavailable",
    "composer-models",
    "composer-levels-compact",
    "composer-models-empty",
    "composer-models-compact",
    "composer-workspace-speed",
    "composer-level-preview",
    "composer-no-level",
];

struct Sheet {
    target: Target,
    width: f32,
    query: &'static str,
    current: ModelSelection,
    shown: Shown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    Picker,
    Levels,
    Collapsed,
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let target = self.target;
        let choices = Choices::new(
            Arc::new(catalog()),
            &ProviderName::from(ProviderName::LOCAL),
            None,
            Some(self.current.clone()),
            |_| true,
        );
        let mut control = choices.control(target, self.shown == Shown::Picker);
        control.preview = self.shown == Shown::Levels;
        let control = control.draw(window, cx, |_, _, _| {}, |_, _| {});
        let sheet = v_flex()
            .size_full()
            .bg(look::colors(cx).pane)
            .text_color(look::colors(cx).text)
            .typeset(Type::Body, window)
            .p(Space::Medium)
            .gap(Space::Small)
            .items_start();
        if self.shown != Shown::Picker {
            return sheet.justify_end().child(control);
        }
        let picker = cx.new(|cx| {
            let mut p = Picker::new(choices, target, px(self.width), window, cx, |_, _, _| {});
            if !self.query.is_empty() {
                p.set_query(self.query, window, cx);
            }
            p
        });
        sheet.children(match target {
            Target::Workspace => [control.into_any_element(), picker.into_any_element()],
            Target::Chat => [picker.into_any_element(), control.into_any_element()],
        })
    }
}

fn catalog() -> Catalog {
    use AgentKind::{Claude, Codex};
    use Effort::{High, Low, Max, Medium, Xhigh};
    let at = |agent, model, effort| ModelChoice { agent, model: ModelName::named(model), effort };
    let levels = [
        vec![at(Claude, "haiku", Low)],
        vec![at(Claude, "sonnet", Medium)],
        vec![at(Codex, "sol", Medium)],
        vec![at(Codex, "sol", High), at(Claude, "sonnet", Xhigh), at(Claude, "opus", High), at(Claude, "fable", High)],
        vec![at(Codex, "gpt-6.3-astra", Xhigh), at(Codex, "sol", Xhigh), at(Claude, "fable", Xhigh)],
        vec![at(Claude, "opus", Xhigh)],
        vec![at(Claude, "opus", Max)],
    ];
    let preferences = ModelPreferences {
        custom: true,
        rev: protocol::model::Rev::default(),
        start_level_id: ScaleLevelId(4),
        speeds: vec![],
        levels: (1..).zip(levels).map(|(id, choices)| ScaleLevel { id: ScaleLevelId(id), choices }).collect(),
    };
    let mut sol = offer("sol", "GPT-6.2-Sol", &[Low, Medium, High, Xhigh], Medium);
    sol.speeds = vec![Speed::Fast, Speed::from("ultrafast".to_owned())];
    sol.speed_info = Some(protocol::capability::settings::SpeedInfo {
        labels: vec![protocol::capability::settings::ServiceTier {
            id: sol.speeds[1].clone(),
            name: "Ultra fast".into(),
        }],
        order: sol.speeds.clone(),
    });
    let mut claude = protocol::fixtures::claude_models();
    let fable = claude.offered.iter_mut().find(|o| o.model.as_str() == "fable").unwrap();
    fable.label = "Fable 5.2".into();
    fable.resolved_model = Some(ModelName::named("claude-fable-5-2"));
    let opus = claude.offered.iter_mut().find(|o| o.model.as_str() == "opus").unwrap();
    opus.label = "Opus 5.5".into();
    opus.resolved_model = Some(ModelName::named("claude-opus-5-5"));
    let mut offered = vec![sol];
    for n in 1..=96 {
        let mut model = offer("other", &format!("Model {n}"), &[], Effort::Unset);
        model.model = ModelName::try_from(format!("model-{n}")).unwrap();
        offered.push(model);
    }
    let entry = |agent, models| Entry { key: ModelListKey::Static { agent }, choices: Offered::Ready(models) };
    Catalog {
        through: protocol::model::Rev::default(),
        preferences: Some(preferences),
        agents: agents::descriptions(),
        entries: vec![entry(Codex, ModelCatalog { offered, default_model: None }), entry(Claude, claude)],
        defaults: vec![],
        availability: None,
    }
}

#[test]
fn the_composers_show_the_scale_and_the_search_at_both_widths() {
    let text: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
    let usual = ModelSelection {
        agent: AgentKind::Codex,
        model: ModelName::named("sol"),
        effort: Effort::High,
        speed: Speed::Standard,
    };
    let fast = ModelSelection { speed: Speed::Fast, ..usual.clone() };
    let manual = ModelSelection { model: ModelName::named("model-75"), effort: Effort::Unset, ..usual.clone() };
    let fable = ModelSelection { agent: AgentKind::Claude, model: ModelName::named("fable"), ..usual.clone() };
    let cases = [
        (648.0, "", fable.clone()),
        (584.0, "", ModelSelection { effort: Effort::Xhigh, ..fable }),
        (584.0, "opus", usual.clone()),
        (448.0, "", fast.clone()),
        (584.0, "opus ultra", usual.clone()),
        (448.0, "", manual.clone()),
        (584.0, "sol", fast),
        (324.0, "", usual),
        (324.0, "", manual),
    ];
    let mut problems = Vec::new();
    for (name, (width, query, current)) in NAMES.into_iter().zip(cases) {
        let mut cx = headless::app(&text);
        let target = if name == "composer-workspace-speed" { Target::Workspace } else { Target::Chat };
        let shown = match name {
            "composer-level-preview" => Shown::Levels,
            "composer-no-level" => Shown::Collapsed,
            _ => Shown::Picker,
        };
        let height = if shown == Shown::Picker { 484.0 } else { 52.0 };
        let picture = headless::draw(&mut cx, size(px(width + 24.0), px(height)), move |_| Sheet {
            target,
            width,
            query,
            current,
            shown,
        });
        problems.extend(DESKTOP.look_at(name, &picture));
    }
    report(&problems);
}
