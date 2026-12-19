use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{AppContext as _, TestAppContext};
use protocol::capability::approvals::Sandbox;
use protocol::capability::settings::{Effort, EffortOffer, ModelCatalog, ModelOffer, Stage};
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::model::{AccountSource, AgentKind, ModelName, Session, SessionStatus};
use test_hub::TestHub;

use crate::support::Ui;

/// What it's left on is what the next chat the keyboard opens keeps.
struct Choosing {
    agent: AgentKind,
    item: &'static str,
    starts_on: (&'static str, Effort),
    picked: Vec<Picked>,
    left_on: (&'static str, Effort),
}

struct Picked {
    item: &'static str,
    model: Option<&'static str>,
    effort: Option<Effort>,
}

fn cases() -> [Choosing; 2] {
    let picked = |item, model, effort| Picked { item, model, effort };
    [
        Choosing {
            agent: AgentKind::Codex,
            item: "New Codex chat",
            starts_on: ("orchard", Effort::Low),
            picked: vec![
                picked("deep", None, Effort::parse("deep")),
                // Its supported default effort.
                picked("Meadow", Some("meadow"), Some(Effort::Medium)),
            ],
            left_on: ("meadow", Effort::Medium),
        },
        Choosing {
            agent: AgentKind::Antigravity,
            item: "New Antigravity chat",
            starts_on: ("gemini-4-neon", Effort::High),
            picked: vec![
                picked("Gemini 4 Hydrogen", Some("gemini-4-hydrogen"), None),
                picked("Extra high", None, Some(Effort::Xhigh)),
                picked("Gemini 4 Argon", Some("gemini-4-argon"), Some(Effort::Medium)),
            ],
            left_on: ("gemini-4-argon", Effort::Medium),
        },
    ]
}

fn on(session: &Session) -> (AgentKind, &str, Effort) {
    (session.agent, session.model.as_str(), session.effort.clone())
}

#[gpui_kit::test]
fn choosing_another_agent_and_then_using_the_keyboard_keeps_each_chats_agent(cx: &mut TestAppContext) {
    let hub = codex_hub();
    let project = hub.project("signals");
    hub.offer_models(AgentKind::Codex, &codex_models());
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let client = hub.connect("test").unwrap();
    hub.wire().omit_model_records();
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    let claude = ui.active_chat();

    for case in cases() {
        let agent = case.agent;
        let before = (ui.open_chats().len(), ui.active_chat());
        ui.pick_item("new-tab", case.item);
        // The error bar's text isn't among what the window says it shows, so a chat the hub refused says why here.
        ui.wait_saying(
            &format!("{agent:?}: the new chat"),
            |ui| ui.open_chats().len() == before.0 + 1 && ui.active_chat() != before.1,
            |ui| format!("the app's error is {:?}", ui.view().error),
        );
        let chosen = ui.active_chat();
        let (model, effort) = case.starts_on;
        assert_eq!(on(&test_hub::listed_session(&client, &chosen)), (agent, model, effort), "{agent:?}: the new chat");
        assert_eq!(
            test_hub::listed_session(&client, &claude).agent,
            AgentKind::Claude,
            "{agent:?}: the first chat's kept"
        );
        for picked in &case.picked {
            pick(&mut ui, picked, agent);
        }

        ui.press("secondary-t");

        ui.wait(&format!("{agent:?}: another chat"), |ui| {
            ui.open_chats().len() == before.0 + 2 && ui.active_chat() != chosen
        });
        let (model, effort) = case.left_on;
        let next = test_hub::listed_session(&client, &ui.active_chat());
        assert_eq!(on(&next), (agent, model, effort), "{agent:?}: the keyboard's chat keeps what was picked");
    }
}

/// Each kind has its own modes: Codex's sandbox keeps a plan to reading, and Claude's has none.
#[gpui_kit::test]
fn plan_mode_in_the_dialog_follows_the_picked_agent(cx: &mut TestAppContext) {
    let hub = codex_hub();
    hub.project("signals");
    hub.wire().omit_model_records();
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    let mode = |ui: &Ui<'_>| ui.cx.read_entity(&ui.dialog(), |d, _| d.mode());
    ui.open_new_workspace();
    ui.press("shift-tab");
    assert_eq!(mode(&ui), Some(protocol::fixtures::plan_mode()), "Claude's");

    ui.pick_item("new-workspace-agent", "Codex");
    let codex = mode(&ui).expect("still planning");
    assert!(codex.plan && codex.sandbox == Some(Sandbox::ReadOnly), "Codex's: {codex:?}");

    ui.pick_item("new-workspace-agent", "Claude Code");
    assert_eq!(mode(&ui), Some(protocol::fixtures::plan_mode()), "Claude's again");
    ui.press("shift-tab");
    assert_eq!(mode(&ui), None, "off, for the mode Claude starts a chat in");
}

/// Waits for the chat to show it, since the next shortcut reads the app's session, once the hub's answer has arrived.
fn pick(ui: &mut Ui<'_>, picked: &Picked, agent: AgentKind) {
    let pane = ui.pane().unwrap();
    ui.wait("the chat model catalog", |ui| ui.has("model-picker") && !ui.has("load-models"));
    ui.click("model-picker");
    ui.wait(picked.item, |ui| ui.shows_label("agent-picker-panel", picked.item));
    ui.click_label(picked.item);
    ui.press("escape");
    ui.wait(&format!("{agent:?}: {} shown", picked.item), |ui| {
        ui.cx.read_entity(&pane, |p, _| {
            p.session().is_some_and(|s| {
                picked.model.is_none_or(|model| s.model.as_str() == model)
                    && picked.effort.as_ref().is_none_or(|effort| &s.effort == effort)
            })
        })
    });
}

fn codex_hub() -> TestHub {
    TestHub::builder().agents(agents::descriptions()).build()
}

fn codex_models() -> ModelCatalog {
    let offer = |model, label: &str, efforts: Vec<Effort>, default| ModelOffer {
        model: ModelName::named(model),
        label: label.into(),
        description: None,
        model_provider: None,
        efforts: efforts.into_iter().map(EffortOffer::Id).collect(),
        default_effort: Some(default),
        speeds: Vec::new(),
        inputs: Vec::new(),
        context_tokens: None,
        price: None,
        stage: Stage::Current,
    };
    ModelCatalog {
        default_model: Some(ModelName::named("orchard")),
        offered: vec![
            offer("orchard", "Orchard", vec![Effort::Low, Effort::parse("deep").unwrap()], Effort::Low),
            offer("meadow", "Meadow", vec![Effort::Medium], Effort::Medium),
        ],
    }
}

#[gpui_kit::test]
fn identifying_the_machines_login_keeps_the_list_of_models(cx: &mut TestAppContext) {
    let hub = codex_hub();
    let project = hub.project("signals");
    hub.offer_models(AgentKind::Codex, &codex_models());
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    hub.update_session(&chat, |s| {
        s.agent = AgentKind::Codex;
        s.model = ModelName::named("orchard");
        s.effort = Effort::Low;
    });
    hub.wire().omit_model_records();
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.wait("the model from the machine's list", |ui| ui.texts_shown().contains("Orchard"));
    let before = hub.asked().count("models_for");

    hub.update_session(&chat, |s| {
        s.account_source = Some(AccountSource::Ambient);
        s.account = Some("personal".into());
    });
    let pane = ui.pane().unwrap();
    ui.wait("the machine's account", |ui| {
        ui.cx.read_entity(&pane, |p, _| p.session().is_some_and(|s| s.account.is_some()))
    });
    assert!(ui.has("model-picker"), "{}", ui.texts_shown());

    assert_eq!(hub.asked().count("models_for"), before);
    // The hub has no such login. Delay that refusal until the chat is back on the machine's login.
    let replies = &hub.wire().held_replies;
    replies.hold();
    hub.update_session(&chat, |s| s.account_source = Some(AccountSource::Hub));
    ui.wait("the hub login's list", |ui| {
        hub.asked().count("models_for") > before && replies.held() > 0 && ui.has("load-models")
    });
    let next = hub.wire().hold(|request| matches!(request, ClientRequest::ModelsFor(_)));
    hub.update_session(&chat, |s| s.account_source = Some(AccountSource::Ambient));
    ui.wait("the machine's list requested again", |_| next.held() > 0);
    replies.let_go();
    super::catching_up::throughout(&mut ui, "the old refusal belongs to the hub login", |ui| {
        ui.has("load-models") && !ui.texts_shown().contains("Retry")
    });
    next.let_go();
    ui.wait("the machine's offer", |ui| ui.texts_shown().contains("Orchard") && !ui.has("load-models"));
}

#[gpui_kit::test]
fn an_open_picker_withdraws_the_previous_logins_models_even_when_the_name_stays(cx: &mut TestAppContext) {
    use protocol::capability::settings::Models;
    use protocol::model::LoginToken;

    let mut agent = agents::descriptions().into_iter().find(|a| a.kind == AgentKind::Claude).unwrap();
    agent.capabilities.settings.models = Some(Models::Discoverable { direct: None });
    let hub = TestHub::builder().agents(vec![agent]).build();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let client = hub.connect("test").unwrap();
    let connect = |token, id| client.account_connect(AgentKind::Claude, "Work", LoginToken::new(token), id).unwrap();
    let login = connect("synthetic-first", None);
    hub.update_session(&chat, |session| {
        session.account_source = Some(AccountSource::Hub);
        session.account = Some(login.id.clone());
        session.model = ModelName::named("orchard");
        session.effort = Effort::Low;
    });
    hub.on_model_preflight(|_, _| Ok(codex_models()));
    hub.wire().omit_model_records();
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.wait("the first login's label", |ui| ui.texts_shown().contains("Orchard"));
    ui.click("model-picker");
    ui.wait("the first login's alternatives", |ui| ui.shows_label("agent-picker-panel", "Meadow"));

    let next = hub.wire().hold(|request| matches!(request, ClientRequest::ModelsFor(asked) if !asked.again));
    hub.on_model_preflight(|_, _| {
        let offer = protocol::fixtures::offer("grove", "Grove", &[Effort::High], Effort::High);
        Ok(ModelCatalog { offered: vec![offer], default_model: None })
    });
    let renewed = connect("synthetic-second", Some(login.id.clone()));
    assert_eq!(renewed.id, login.id);
    ui.wait("fresh demand on the same chat", |ui| next.held() == 1 && ui.has("load-models"));
    assert!(!ui.shows_label("agent-picker-panel", "Meadow"));
    assert!(!ui.shows_label("agent-picker-panel", "Orchard"));
    next.let_go();
    ui.wait("the new login's choices", |ui| ui.shows_label("agent-picker-panel", "Grove"));
    assert!(!ui.shows_label("agent-picker-panel", "Meadow"));
    assert_eq!(ui.active_chat(), chat);
}

#[gpui_kit::test]
fn discovery_can_be_retried_before_the_first_workspace(cx: &mut TestAppContext) {
    let hub = codex_hub();
    hub.project("signals");
    let repaired = Arc::new(AtomicBool::new(false));
    let is_repaired = Arc::clone(&repaired);
    hub.on_model_preflight(move |_agent, _origin| {
        if is_repaired.load(Ordering::SeqCst) {
            Ok(codex_models())
        } else {
            Err(ApiError::new(ErrorCode::Worker, "no catalog yet"))
        }
    });
    let client = hub.connect("test").unwrap();
    hub.wire().omit_model_records();
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.wait("the project", |ui| ui.view().records().projects().len() == 1);
    ui.open_new_workspace();
    ui.input("read the project");
    ui.pick_item("new-workspace-agent", "Codex");
    ui.wait("a failed model lookup", |ui| ui.texts_shown().contains("Retry"));
    assert_eq!(ui.dialog_text(), "read the project");
    assert!(client.records().unwrap().workspaces.is_empty());
    repaired.store(true, Ordering::SeqCst);
    ui.click("load-models");
    ui.wait("models from the repaired CLI", |ui| ui.has("new-workspace-model"));
    ui.pick_item("new-workspace-model", "deep");
    ui.press("escape");
    let check = hub.wire().hold(|request| matches!(request, ClientRequest::ModelsFor(asked) if !asked.again));
    ui.open_new_workspace();
    ui.wait("the reopened dialog to check which list applies", |_| check.held() > 0);
    assert!(ui.has("new-workspace-model"), "the saved choices stay visible during the check");
    check.let_go();
    ui.click("new-workspace-create");
    ui.wait_for_a_new_workspace(0);
    let session = test_hub::listed_session(&client, &ui.active_chat());
    assert_eq!(session.model.as_str(), "orchard");
    assert_eq!(session.effort.as_str(), Some("deep"));
}

#[gpui_kit::test]
fn switching_in_the_picker_keeps_the_chat_draft_files_and_plan_mode(cx: &mut TestAppContext) {
    let hub = codex_hub();
    let project = hub.project("signals");
    hub.offer_models(AgentKind::Codex, &codex_models());
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    hub.wire().omit_model_records();
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    ui.paste_text("Review the plan");
    ui.attach_a_file("notes.txt", "Keep the timeout.");
    ui.press("shift-tab");
    ui.wait("plan mode", |ui| ui.chat_mode().is_some_and(|mode| mode.plan));
    ui.click("model-picker");
    ui.click_label("Codex");
    ui.wait_saying(
        "Codex's choices",
        |ui| ui.shows_label("agent-picker-panel", "Meadow"),
        |ui| format!("{:?} {}", ui.view().error.clone(), ui.texts_shown()),
    );
    assert_eq!(ui.active_chat(), chat);
    assert_eq!(ui.composer_text(), "Review the plan");
    assert_eq!(ui.attached(), ["notes.txt"]);
    let switched = hub.session(&chat).unwrap();
    assert_eq!(on(&switched), (AgentKind::Codex, "orchard", Effort::Low));
    assert!(switched.mode.plan && switched.mode.sandbox == Some(Sandbox::ReadOnly));
    assert_eq!(switched.status, SessionStatus::Idle);
    ui.click_label("Meadow");
    let pane = ui.pane().unwrap();
    let chosen = (AgentKind::Codex, "meadow", Effort::Medium);
    ui.wait("Meadow and its supported effort", |ui| {
        ui.cx.read_entity(&pane, |p, _| p.session().is_some_and(|s| s.id == chat && on(s) == chosen))
            && ui.shows_label("agent-picker-panel", "Medium")
            && ui.shows_label("agent-picker-panel", "Claude Code")
    });
    assert_eq!(on(&hub.session(&chat).unwrap()), chosen);
    ui.click_label("Claude Code");
    ui.wait_saying(
        "Claude's choices",
        |ui| {
            ui.cx.read_entity(&pane, |p, _| p.session().is_some_and(|s| s.id == chat && s.agent == AgentKind::Claude))
                && ui.shows_label("agent-picker-panel", "Sonnet")
        },
        |ui| format!("{:?} {:?}", ui.view().error.clone(), ui.labels_in("agent-picker-panel")),
    );
    ui.press("escape");
    assert_eq!(ui.composer_text(), "Review the plan");
    assert_eq!(ui.attached(), ["notes.txt"]);
    assert_eq!(ui.chat_mode(), Some(protocol::fixtures::plan_mode()));
}
