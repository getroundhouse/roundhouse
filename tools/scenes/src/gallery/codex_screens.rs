use protocol::capability::settings::Effort;
use protocol::model::{AgentKind, ModelList, ModelListKey, ModelLookup, ModelName, Rev, Title};
use test_hub::TestHub;

use super::frame::{Frame, TABS_MENU};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{converse, sidebar};

const MODELS: [(&str, &str, Effort, bool); 8] = [
    ("gpt-6.1-sol", "GPT-6.1 Sol", Effort::Low, true),
    ("gpt-6-astra", "GPT-6 Astra", Effort::Medium, true),
    ("gpt-6.1-terra", "GPT-6.1 Terra", Effort::Low, true),
    ("gpt-6-sol", "GPT-6 Sol", Effort::Medium, true),
    ("gpt-6-luna", "GPT-6 Luna", Effort::Medium, false),
    ("gpt-5.6-sol", "GPT-5.6 Sol", Effort::Low, true),
    ("gpt-5.6-terra", "GPT-5.6 Terra", Effort::Medium, true),
    ("gpt-5.6-luna", "GPT-5.6 Luna", Effort::Medium, false),
];

pub fn models() -> protocol::capability::settings::ModelCatalog {
    use protocol::capability::settings::{Input, ModelCatalog, ModelOffer, Stage};
    ModelCatalog {
        default_model: Some(ModelName::named("gpt-6.1-sol")),
        offered: MODELS
            .into_iter()
            .map(|(model, label, effort, ultra)| ModelOffer {
                model: ModelName::named(model),
                label: label.into(),
                description: None,
                model_provider: Some("OpenAI".into()),
                efforts: Effort::ALL
                    .into_iter()
                    .filter(|level| ultra || *level != Effort::Ultra)
                    .map(protocol::capability::settings::EffortOffer::Id)
                    .collect(),
                default_effort: Some(effort),
                resolved_model: None,
                speed_info: None,
                speeds: Vec::new(),
                inputs: vec![Input::Images],
                context_tokens: None,
                price: None,
                stage: Stage::Current,
                credit_plans: Vec::new(),
            })
            .collect(),
    }
}

const ANTIGRAVITY_MODELS: [(&str, &str, &[Effort], Effort); 7] = [
    ("gemini-4-neon", "Gemini 4 Neon", &[Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh], Effort::High),
    ("gemini-4-carbon", "Gemini 4 Carbon", &[Effort::Low, Effort::Medium, Effort::High], Effort::Medium),
    (
        "gemini-4-hydrogen",
        "Gemini 4 Hydrogen",
        &[Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh],
        Effort::High,
    ),
    ("gemini-4-argon", "Gemini 4 Argon", &[Effort::Low, Effort::Medium, Effort::High], Effort::Medium),
    ("gemini-3.8-flash", "Gemini 3.8 Flash", &[Effort::Low, Effort::Medium, Effort::High], Effort::Low),
    ("claude-opus-5-5", "Claude Opus 5.5", &[Effort::Low, Effort::Medium, Effort::High], Effort::Medium),
    ("claude-sonnet-5-5", "Claude Sonnet 5.5", &[Effort::Low, Effort::Medium, Effort::High], Effort::Medium),
];

pub fn antigravity_models() -> protocol::capability::settings::ModelCatalog {
    use protocol::capability::settings::{Input, ModelCatalog, ModelOffer, Stage};
    ModelCatalog {
        default_model: Some(ModelName::named(ANTIGRAVITY_MODELS[0].0)),
        offered: ANTIGRAVITY_MODELS
            .into_iter()
            .map(|(model, label, efforts, default)| ModelOffer {
                model: ModelName::named(model),
                label: label.into(),
                description: None,
                model_provider: Some("Google".into()),
                efforts: efforts.iter().cloned().map(protocol::capability::settings::EffortOffer::Id).collect(),
                default_effort: Some(default),
                resolved_model: None,
                speed_info: None,
                speeds: Vec::new(),
                inputs: vec![Input::Images],
                context_tokens: None,
                price: None,
                stage: Stage::Current,
                credit_plans: Vec::new(),
            })
            .collect(),
    }
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn titled_with_agents() -> TestHub {
    let hub = TestHub::builder().agents(agents::descriptions()).build();
    let focus = sidebar(&hub);
    converse(&hub, &focus);
    let titles = [
        ("alder", "Fix the login redirect"),
        ("birch", "Speed up opening a large diff"),
        ("cedar", "Ask before deleting files"),
        (FOCUS, "Show PR state in the sidebar"),
        ("elm", "Retry a failed setup"),
        ("fir", "Read settings from TOML"),
    ];
    for (name, title) in titles {
        let id = hub.find_workspace(name).unwrap();
        hub.update_workspace(&id, |w| w.title = Title::tidied(title));
    }
    hub
}

fn asking_models() -> TestHub {
    use protocol::model::{Account, AccountDefault, HeldLogin, ModelService};

    let hub = titled_with_agents();
    let account = Account {
        login_agent: Some(AgentKind::Codex),
        held_login: Some(HeldLogin { connected_at_ms: test_hub::NOW_MS - test_hub::HOUR_MS, ends_at_ms: None }),
        ..protocol::fixtures::account("codex-login-0001")
    };
    hub.accounts().add(&account);
    hub.accounts().set_default(&AccountDefault {
        agent: AgentKind::Codex,
        account: account.id.clone(),
        automatic: false,
    });
    let key = ModelListKey::Direct { agent: AgentKind::Codex, service: ModelService::OpenAi, account: account.id };
    hub.add_model_list(ModelList { key, lookup: ModelLookup::Asking, rev: Rev::default() }, None);
    hub
}

pub(super) fn offered() -> TestHub {
    let hub = titled_with_agents();
    let mut codex = models();
    let mut astra = protocol::fixtures::offer("gpt-6.3-astra", "Astra", &Effort::ALL, Effort::Medium);
    astra.speeds = vec![protocol::capability::settings::Speed::Fast];
    let sol = protocol::fixtures::offer("gpt-6.2-sol", "Sol", &Effort::ALL, Effort::Medium);
    codex.offered.splice(0..0, [astra, sol]);
    hub.offer_models(AgentKind::Codex, &codex);
    hub.offer_models(AgentKind::Antigravity, &antigravity_models());
    hub
}

pub(super) const SCREENS: &[Screen] = &[
    Screen {
        name: "new-workspace-agents",
        hub: Some(|| super::worlds::with_opus_draft(offered())),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("create"),
            Step::WaitFor("new-workspace-provider"),
            Step::Click("new-workspace-model"),
            Step::Click("picker-models"),
            Step::Click("filter-agents"),
        ],
    },
    Screen {
        name: "codex-models",
        hub: Some(offered),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("create"),
            Step::Click("new-workspace-model"),
            Step::Click("picker-models"),
            Step::Click("filter-agents"),
            Step::ClickItem("Codex"),
        ],
    },
    Screen {
        name: "codex-models-loading",
        hub: Some(asking_models),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("create"),
            Step::Click("new-workspace-model"),
            Step::Click("picker-models"),
            Step::Click("filter-agents"),
            Step::ClickItem("Codex"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "antigravity-models",
        hub: Some(offered),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("create"),
            Step::Click("new-workspace-model"),
            Step::Click("picker-models"),
            Step::Click("filter-agents"),
            Step::ClickItem("Antigravity"),
        ],
    },
    Screen {
        name: "new-chat-agents",
        hub: Some(offered),
        frame: TABS_MENU,
        steps: &[Step::Select(FOCUS), Step::Click("new-tab")],
    },
];
