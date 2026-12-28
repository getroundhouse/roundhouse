use gpui_kit::component::v_flex;
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _};
use look::Space;
use look::on_boards::Undecided;
use protocol::capability::settings::{Effort, EffortOffer, ModelCatalog, ModelOffer, Stage};
use protocol::model::{AgentDescription, AgentKind, ModelName};

use crate::AgentPicker;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentMenu {
    ClaudeCode,
    Codex,
    Antigravity,
    Working,
    Queued,
    NeedsLogin,
}

const CLAUDE: &[(&str, &str)] = &[("fable", "Fable"), ("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")];
const CODEX: &[(&str, &str)] = &[
    ("gpt-6-luna", "GPT-6 Luna"),
    ("gpt-6-sol", "GPT-6 Sol"),
    ("gpt-6-astra", "GPT-6 Astra"),
    ("gpt-6.1-terra", "GPT-6.1 Terra"),
    ("gpt-6.1-sol", "GPT-6.1 Sol"),
    ("gpt-5.6-sol", "GPT-5.6 Sol"),
    ("gpt-5.6-terra", "GPT-5.6 Terra"),
    ("gpt-5.6-luna", "GPT-5.6 Luna"),
];
const ANTIGRAVITY: &[(&str, &str)] = &[
    ("neon", "Gemini 4 Neon"),
    ("carbon", "Gemini 4 Carbon"),
    ("hydrogen", "Gemini 4 Hydrogen"),
    ("argon", "Gemini 4 Argon"),
    ("flash", "Gemini 3.8 Flash"),
    ("opus", "Claude Opus 5.5"),
    ("sonnet", "Claude Sonnet 5.5"),
];

fn agent(
    kind: AgentKind,
    name: &str,
    models: &[(&'static str, &str)],
    levels: &[Effort],
) -> (AgentDescription, ModelCatalog) {
    let offered = models
        .iter()
        .map(|&(model, label)| ModelOffer {
            model: ModelName::named(model),
            label: label.to_owned(),
            description: None,
            model_provider: None,
            efforts: levels.iter().cloned().map(EffortOffer::Id).collect(),
            default_effort: None,
            resolved_model: None,
            speed_info: None,
            speeds: Vec::new(),
            inputs: Vec::new(),
            context_tokens: None,
            price: None,
            stage: Stage::Current,
            credit_plans: Vec::new(),
        })
        .collect();
    let description = AgentDescription {
        kind,
        name: name.to_owned(),
        managed_version: None,
        capabilities: protocol::capability::Capabilities::default(),
        usage_heading: String::new(),
        sign_in: None,
        login: None,
    };
    (description, ModelCatalog { offered, default_model: None })
}

pub fn agent_picker(view: AgentMenu) -> Undecided {
    Undecided::new(move |window, cx| {
        let offered = [
            agent(AgentKind::Claude, "Claude Code", CLAUDE, &Effort::ALL[..5]),
            agent(AgentKind::Codex, "Codex", CODEX, &Effort::ALL),
            agent(AgentKind::Antigravity, "Antigravity", ANTIGRAVITY, &Effort::ALL[..4]),
        ];
        let agents: Vec<_> = offered.iter().map(|(desc, _)| desc.clone()).collect();
        let (index, model, effort) = match view {
            AgentMenu::ClaudeCode | AgentMenu::Working | AgentMenu::Queued | AgentMenu::NeedsLogin => {
                (0, "opus", Effort::Xhigh)
            }
            AgentMenu::Codex => (1, "gpt-6-luna", Effort::Low),
            AgentMenu::Antigravity => (2, "hydrogen", Effort::Xhigh),
        };
        let blocked = match view {
            AgentMenu::Working => Some("Wait for this turn to finish before switching agents."),
            AgentMenu::Queued => Some("Send or remove queued prompts before switching agents."),
            AgentMenu::ClaudeCode | AgentMenu::Codex | AgentMenu::Antigravity | AgentMenu::NeedsLogin => None,
        };
        let login: &[AgentKind] = if view == AgentMenu::NeedsLogin { &[AgentKind::Codex] } else { &[] };
        let picker = AgentPicker::new(
            "model",
            &agents,
            offered[index].0.kind,
            Some(&offered[index].1),
            &ModelName::named(model),
            &effort,
            |_, _, _| {},
        )
        .availability(blocked.map(str::to_owned), login);
        v_flex()
            .w_full()
            .items_start()
            .gap(Space::XSmall)
            .child(picker.panel(&cx.focus_handle(), window, cx))
            .child(picker.button(cx).on(true))
            .into_any_element()
    })
}
