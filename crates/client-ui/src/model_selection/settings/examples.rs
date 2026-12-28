use std::sync::Arc;

use gpui_kit::component::v_flex;
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{Space, Type, Typeset as _};
use protocol::capability::settings::{Effort, ModelCatalog, ServiceTier, Speed, SpeedInfo};
use protocol::client::agent_catalog::{AgentAvailability, AvailabilityStatus, Catalog, Choices as Offers, Entry};
use protocol::fixtures::{claude, claude_models, offer};
use protocol::model::{AgentDescription, AgentKind, ModelListKey, ModelName, ProviderName, Rev};
use protocol::model_scale::{
    ModelChoice, ModelPreferences, ModelSpeed, START_LEVEL, ScaleLevel, ScaleLevelId, recommended,
};

use super::super::Choices;
use super::{Assignment, Editor, Page, Preview};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Example {
    StartRow,
    OnlyClaude,
    NoAgents,
    GlobalMenu,
    NoMatch,
    Empty,
    UnavailableStart,
    NarrowSpeeds,
    StartRowMenu,
    ModelMenu,
    Reordered,
    Unavailable,
    Restore,
    Saved,
    Crowded,
    Solo,
    Speed,
    SpeedFast,
    FasterOnly,
    Add,
    Move,
    Organize,
    Insert,
    Remove,
    Narrow,
    NarrowLevel,
}

impl Example {
    pub fn narrow(self) -> bool {
        matches!(self, Self::Narrow | Self::NarrowLevel | Self::NarrowSpeeds)
    }

    pub fn draw(self, w: &mut Window, cx: &mut App) -> Div {
        let width = px(if self.narrow() { 504.0 } else { 880.0 });
        let state = w.use_keyed_state(gpui_kit::SharedString::from(format!("settings-{self:?}")), cx, |w, cx| {
            self.example_editor(width, w, cx)
        });
        let editor = state.read(cx).clone();
        let pane = v_flex()
            .relative()
            .w(width)
            .p(Space::XXLarge)
            .bg(look::colors(cx).pane)
            .text_color(look::colors(cx).text)
            .typeset(Type::Body, w)
            .child(editor.clone());
        if self == Self::Restore {
            let dialog = Editor::restore_dialog(&editor.read(cx).prefs, &editor.downgrade());
            pane.child(div().absolute().top(px(158.0)).left(px(198.0)).child(look::shown_dialog(dialog, w, cx)))
        } else if matches!(self, Self::ModelMenu | Self::Organize) {
            let level = self == Self::Organize;
            let menu = editor.update(cx, |t, cx| t.shown_menu(level, w, cx));
            pane.child(div().absolute().top(px(if level { 224.0 } else { 381.0 })).right(Space::XXLarge).child(menu))
        } else {
            pane
        }
    }

    fn example_editor(self, width: gpui_kit::Pixels, w: &mut Window, cx: &mut App) -> gpui_kit::Entity<Editor> {
        let catalog = Arc::new(self.catalog());
        let choices = |only_claude: bool| {
            Choices::new(catalog.clone(), &ProviderName::from(ProviderName::LOCAL), None, None, |agent| {
                !only_claude || agent == AgentKind::Claude
            })
        };
        let preview = if self == Self::StartRowMenu {
            Preview { workspace: Some(("this Mac".into(), choices(true))), chat: None }
        } else if self == Self::UnavailableStart {
            Preview { workspace: Some(("this Mac".into(), choices(false))), chat: None }
        } else if self == Self::Unavailable {
            Preview { chat: Some(choices(true)), workspace: None }
        } else {
            Preview::default()
        };
        let level = (self != Self::Narrow).then_some(START_LEVEL);
        let Some(editor) = Editor::open(catalog, preview, level, width - Space::XXLarge.size() * 2.0, w, cx) else {
            panic!("invalid settings example");
        };
        editor.update(cx, |t, cx| self.prepare(t, w, cx));
        editor
    }

    fn prepare(self, t: &mut Editor, w: &mut Window, cx: &mut gpui_kit::Context<Editor>) {
        match self {
            Self::StartRowMenu | Self::GlobalMenu | Self::UnavailableStart => t.start_open = true,
            Self::Speed | Self::SpeedFast | Self::FasterOnly | Self::NarrowSpeeds => {
                t.page = Page::Speeds;
                t.faster = self == Self::FasterOnly;
            }
            Self::Insert | Self::Remove => {
                t.change_length(3, self == Self::Remove, cx);
                if self == Self::Insert
                    && let Page::Length(form) = &mut t.page
                {
                    form.choice = Some(claude_model("opus", Effort::Max));
                }
            }
            Self::Add | Self::Move | Self::NoMatch => {
                t.assign(Assignment::Add(3), w, cx);
                if let Page::Assign(picker, _) = &t.page {
                    let text = if self == Self::Move {
                        "sol xhigh"
                    } else if self == Self::NoMatch {
                        "orion"
                    } else {
                        "opus max"
                    };
                    picker.update(cx, |p, cx| p.set_query(text, w, cx));
                }
            }
            Self::StartRow
            | Self::OnlyClaude
            | Self::NoAgents
            | Self::ModelMenu
            | Self::Reordered
            | Self::Empty
            | Self::Unavailable
            | Self::Restore
            | Self::Saved
            | Self::Crowded
            | Self::Solo
            | Self::Organize
            | Self::Narrow
            | Self::NarrowLevel => {}
        }
    }

    fn availability(self) -> Option<Vec<AgentAvailability>> {
        matches!(self, Self::OnlyClaude | Self::NoAgents).then(|| {
            [AgentKind::Codex, AgentKind::Claude, AgentKind::Antigravity]
                .map(|agent| {
                    let connected = self == Self::OnlyClaude && agent == AgentKind::Claude;
                    AgentAvailability {
                        agent,
                        provider: ProviderName::from(ProviderName::LOCAL),
                        status: if connected {
                            AvailabilityStatus::Available
                        } else {
                            AvailabilityStatus::Unconfigured
                        },
                    }
                })
                .into()
        })
    }

    fn preferences(self) -> ModelPreferences {
        let mut prefs = ModelPreferences {
            rev: Rev::default(),
            custom: false,
            start_level_id: START_LEVEL,
            levels: recommended(),
            speeds: vec![],
        };
        match self {
            Self::Reordered => prefs.levels[3].choices.swap(1, 2),
            Self::Saved => prefs.levels[3].choices.swap(0, 1),
            Self::Solo => {
                for level in &mut prefs.levels {
                    level.choices.truncate(1);
                }
            }
            Self::Restore | Self::Crowded => {
                for (n, model, effort) in [(8, "fable", Effort::High), (9, "opus", Effort::Max)] {
                    prefs.levels.push(ScaleLevel { id: ScaleLevelId(n), choices: vec![claude_model(model, effort)] });
                }
                prefs.start_level_id = ScaleLevelId(if self == Self::Restore { 9 } else { 3 });
            }
            Self::Speed | Self::SpeedFast | Self::FasterOnly | Self::NarrowSpeeds => {
                prefs.speeds.push(ModelSpeed {
                    agent: AgentKind::Claude,
                    model: ModelName::named("opus"),
                    speed: Speed::Fast,
                });
                if self != Self::Speed {
                    prefs.speeds.push(ModelSpeed {
                        agent: AgentKind::Codex,
                        model: ModelName::named("gpt-6.2-sol"),
                        speed: Speed::Fast,
                    });
                }
            }
            Self::StartRow
            | Self::OnlyClaude
            | Self::NoAgents
            | Self::GlobalMenu
            | Self::NoMatch
            | Self::Empty
            | Self::UnavailableStart
            | Self::StartRowMenu
            | Self::ModelMenu
            | Self::Unavailable
            | Self::Add
            | Self::Move
            | Self::Organize
            | Self::Insert
            | Self::Remove
            | Self::Narrow
            | Self::NarrowLevel => {}
        }
        prefs.custom = prefs.levels != recommended();
        prefs
    }

    fn catalog(self) -> Catalog {
        let mut entries = Vec::new();
        let mut agents = Vec::new();
        for (kind, name, mut models) in [
            (AgentKind::Codex, "Codex", models(&[("gpt-6.2-sol", "GPT-6.2 Sol"), ("gpt-6.3-astra", "GPT-6.3 Astra")])),
            (AgentKind::Claude, "Claude Code", claude_models()),
            (
                AgentKind::Antigravity,
                "Antigravity",
                models(&[("gemini-4-neon", "Gemini 4 Neon"), ("gemini-helium", "Gemini Helium")]),
            ),
        ] {
            agents.push(AgentDescription { kind, name: name.into(), ..claude() });
            for row in &mut models.offered {
                if kind == AgentKind::Codex {
                    let ultra = Speed::from("ultrafast".to_owned());
                    row.speeds = vec![Speed::Fast, ultra.clone()];
                    row.speed_info = Some(SpeedInfo {
                        labels: vec![ServiceTier { id: ultra, name: "Ultra fast".into() }],
                        order: row.speeds.clone(),
                    });
                } else if row.model.as_str() == "opus" {
                    row.resolved_model = Some(ModelName::named("claude-opus-5-5"));
                    row.label = "Opus 5.5".into();
                    row.speeds = vec![Speed::Fast];
                }
            }
            if self == Self::UnavailableStart {
                models.offered.retain(|o| o.model.as_str() == "sonnet");
            }
            if self != Self::Empty {
                entries.push(Entry { key: ModelListKey::Static { agent: kind }, choices: Offers::Ready(models) });
            }
        }
        Catalog {
            agents,
            entries,
            preferences: Some(self.preferences()),
            through: Rev::default(),
            defaults: vec![],
            availability: self.availability(),
        }
    }
}

fn claude_model(model: &'static str, effort: Effort) -> ModelChoice {
    ModelChoice { agent: AgentKind::Claude, model: ModelName::named(model), effort }
}

fn models(names: &[(&'static str, &str)]) -> ModelCatalog {
    let offered = names.iter().map(|(id, label)| offer(id, label, &Effort::ALL, Effort::Medium)).collect();
    ModelCatalog { offered, default_model: None }
}
