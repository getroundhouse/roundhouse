use serde_json::json;

use super::*;
use crate::capability::approvals::{ApprovalMode, ModeChoice, Modes, Unasked};
use crate::capability::settings::{Effort, ModelCatalog, ModelOffer, Settings};
use crate::fixtures::offer;

const OPUS: ModelName = ModelName::named("opus");
const SONNET: ModelName = ModelName::named("sonnet");
const HAIKU: ModelName = ModelName::named("haiku");

/// An agent offered Opus at two levels and Haiku at one, starting a chat on Opus at High, with plan mode as well as
/// full access, which compacts when asked.
fn described() -> (AgentDescription, ModelCatalog) {
    let mut claims = crate::capability::Capabilities::default();
    claims.approvals.modes = Some(crate::fixtures::modes());
    claims.settings.effort = Some(crate::capability::Claimed {});
    claims.settings.models = Some(crate::capability::Claimed {});
    claims.context.compaction =
        Some(crate::capability::context::Compaction { keeping: crate::capability::context::Keeping::Read });
    let agent = AgentDescription {
        sign_in: None,
        capabilities: claims,
        kind: AgentKind::Claude,
        name: "Agent".to_string(),
        managed_version: None,
        usage_heading: "Agent usage".to_string(),
        login: None,
    };
    let offered = vec![
        offer("opus", "Opus", &[Effort::Low, Effort::High], Effort::High),
        offer("haiku", "Haiku", &[Effort::Low], Effort::Low),
    ];
    (agent, ModelCatalog { offered, default_model: Some(OPUS) })
}

fn setting(effort: Option<Effort>, mode: Option<ApprovalMode>) -> Settings {
    Settings { model: Some(ModelName::named("claude-opus-5-5")), mode, effort, ..Settings::default() }
}

#[test]
fn a_chat_is_given_only_an_effort_and_a_mode_its_agent_is_offered_and_any_model() {
    let (agent, models) = described();
    let plan = crate::fixtures::plan_mode();

    assert_eq!(agent.takes(Some(&models), &setting(Some(Effort::High), Some(plan))), Ok(()));
    assert_eq!(agent.takes(Some(&models), &Settings::default()), Ok(()), "nothing to change");
    assert_eq!(agent.takes(Some(&models), &setting(Some(Effort::Max), None)), Err(NotOffered::Effort));
    assert_eq!(agent.takes(Some(&models), &setting(Some(Effort::Unknown), None)), Err(NotOffered::Effort));
    let haiku_high = Settings { model: Some(HAIKU), effort: Some(Effort::High), ..Settings::default() };
    assert_eq!(agent.takes(Some(&models), &haiku_high), Err(NotOffered::Effort), "a level only another model offers");
    let asks_first = ApprovalMode { unasked: Unasked::Reads, plan: false, ..plan };
    assert_eq!(agent.takes(Some(&models), &setting(None, Some(asks_first))), Err(NotOffered::Mode));
    let mut planless = agent.clone();
    planless.capabilities.approvals.modes.as_mut().unwrap().others.clear();
    assert_eq!(planless.takes(Some(&models), &setting(None, Some(plan))), Err(NotOffered::Mode));
    assert_eq!(planless.modes(), [crate::fixtures::full_access()]);
    assert_eq!(agent.default_mode(), Some(crate::fixtures::full_access()));
    let speedy = Settings { speed: Some(crate::capability::settings::Speed::Fast), ..Settings::default() };
    assert_eq!(agent.takes(Some(&models), &speedy), Err(NotOffered::Settings), "a setting it doesn't claim");
}

/// Claude offered Opus at five levels, starting a chat on it at Extra high, Sonnet at the same five, starting at High,
/// and Haiku with no effort, in full access with plan mode as well.
fn offering_three() -> (AgentDescription, ModelCatalog) {
    let efforts = [Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh, Effort::Max];
    let no_effort =
        ModelOffer { efforts: Vec::new(), default_effort: None, ..offer("haiku", "Haiku", &[], Effort::Low) };
    let offered = vec![
        offer("opus", "Opus", &efforts, Effort::Xhigh),
        offer("sonnet", "Sonnet", &efforts, Effort::High),
        no_effort,
    ];
    (crate::fixtures::claude(), ModelCatalog { offered, default_model: Some(OPUS) })
}

#[test]
fn a_model_an_effort_or_a_mode_the_agent_doesnt_offer_is_refused_in_words_that_say_what_it_offers() {
    let (claude, three) = offering_three();
    let (small, two) = described();
    let mut planless = claude.clone();
    planless.capabilities.approvals.modes.as_mut().unwrap().others.clear();
    let codex = AgentDescription { kind: AgentKind::Codex, ..claude.clone() };
    let asks_first = ApprovalMode { unasked: Unasked::Reads, ..crate::fixtures::full_access() };
    let mut starts_asking = claude.clone();
    starts_asking.capabilities.approvals.modes = Some(Modes { default: asks_first, others: Vec::new() });
    let turbo = Effort::parse("turbo").unwrap();

    let refused = [
        (&claude, Some(&three), Some(ModelName::named("opus-4")), None, None),
        (&claude, Some(&three), None, Some(turbo), None),
        (&claude, Some(&three), Some(HAIKU), Some(Effort::High), None),
        (&planless, Some(&three), None, None, Some(ModeChoice::Plan)),
        (&codex, None, Some(OPUS), None, None),
        (&claude, Some(&three), None, None, Some(ModeChoice::Unknown)),
        (&claude, Some(&three), Some(SONNET), Some(Effort::Unknown), None),
        (&starts_asking, Some(&three), None, None, Some(ModeChoice::Plan)),
        (&small, Some(&two), Some(ModelName::named("opus-4")), None, None),
        (&small, Some(&two), Some(HAIKU), Some(Effort::Max), None),
    ]
    .map(|(agent, models, model, effort, mode)| {
        agent.settings_for(models, model, effort, mode).unwrap_err().to_string()
    });

    assert_eq!(
        refused,
        [
            "claude doesn't offer opus-4 in this project. It offers opus, sonnet and haiku. Leave model out for opus.",
            "opus doesn't take the effort turbo. It takes low, medium, high, xhigh and max. Leave effort out for xhigh.",
            "haiku takes no effort, so leave effort out.",
            "claude has no plan mode. Leave mode out for full_access.",
            "Roundhouse couldn't read which models codex offers in this project. Try again later.",
            "claude has no such mode. Leave mode out for full_access.",
            "sonnet doesn't take that effort. It takes low, medium, high, xhigh and max. Leave effort out for high.",
            "claude has no plan mode.",
            "claude doesn't offer opus-4 in this project. It offers opus and haiku. Leave model out for opus.",
            "haiku doesn't take the effort max. It takes low. Leave effort out for low.",
        ]
    );
    let runs = vec![AgentKind::Claude, AgentKind::Codex];
    let not_run = Refusal::NotRun { asked: AgentKind::Antigravity, runs: runs.clone() };
    assert_eq!(not_run.to_string(), "this hub doesn't run antigravity. It runs claude and codex.");
    let newer = Refusal::NotRun { asked: AgentKind::Unknown, runs };
    assert_eq!(newer.to_string(), "this hub doesn't run that agent. It runs claude and codex.");
    let why = Some("the agent offered no models for this login".to_string());
    assert_eq!(
        Refusal::ModelsUnread { agent: AgentKind::Codex, why }.to_string(),
        "Roundhouse couldn't read which models codex offers in this project: the agent offered no models for this \
         login. Try again later.",
        "with what reading them said"
    );
}

/// As the reason a start's chat wasn't given what was asked, where what to ask instead doesn't apply.
#[test]
fn a_refusals_fact_is_its_first_sentence_without_what_to_ask_for_instead() {
    let opus_4 = ModelName::named("opus-4");
    let refusals = [
        Refusal::NotRun { asked: AgentKind::Antigravity, runs: vec![AgentKind::Claude] },
        Refusal::ModelsUnread { agent: AgentKind::Codex, why: Some("no models for this login.".into()) },
        Refusal::ModelsUnread { agent: AgentKind::Codex, why: None },
        Refusal::Model { agent: AgentKind::Claude, asked: opus_4, offered: vec![OPUS], default: Some(OPUS) },
        Refusal::Effort { model: OPUS, asked: Effort::Max, takes: vec![Effort::Low], default: Effort::Low },
        Refusal::NoEffort { model: HAIKU },
        Refusal::Mode { agent: AgentKind::Claude, asked: ModeChoice::Plan, default: Some(ModeChoice::FullAccess) },
    ];

    let facts = refusals.map(|refusal| refusal.fact());

    assert_eq!(
        facts,
        [
            "this hub doesn't run antigravity",
            "Roundhouse couldn't read which models codex offers in this project: no models for this login",
            "Roundhouse couldn't read which models codex offers in this project",
            "claude doesn't offer opus-4 in this project",
            "opus doesn't take the effort max",
            "haiku takes no effort",
            "claude has no plan mode",
        ]
    );
}

#[test]
fn what_is_left_out_is_what_a_chat_that_names_nothing_starts_on_and_an_effort_left_out_is_the_models_default() {
    let (claude, models) = offering_three();
    let named = |model, effort, mode| claude.settings_for(Some(&models), model, effort, mode).unwrap();
    let plan = crate::fixtures::plan_mode();

    let chosen = [
        named(None, None, None),
        named(Some(SONNET), None, None),
        named(None, Some(Effort::Low), Some(ModeChoice::Plan)),
        named(Some(HAIKU), None, Some(ModeChoice::FullAccess)),
    ];

    let settings =
        |model, effort, mode| Settings { model: Some(model), effort: Some(effort), mode, ..Settings::default() };
    assert_eq!(
        chosen,
        [
            claude.defaults(Some(&models)),
            settings(SONNET, Effort::High, claude.default_mode()),
            settings(OPUS, Effort::Low, Some(plan)),
            settings(HAIKU, Effort::Unset, Some(crate::fixtures::full_access())),
        ]
    );
    for each in &chosen {
        assert_eq!(claude.takes(Some(&models), each), Ok(()), "{each:?}");
    }
}

#[test]
fn a_level_or_a_mode_from_a_newer_peer_is_never_taken_even_if_offered() {
    let newer_mode = ApprovalMode { unasked: Unasked::Unknown, ..crate::fixtures::full_access() };
    let (mut newer, _) = described();
    newer.capabilities.approvals.modes.as_mut().unwrap().others.push(newer_mode);
    let newer_level = offer("opus", "Opus", &[Effort::Unknown], Effort::Unknown);
    let catalog = ModelCatalog { offered: vec![newer_level], default_model: None };

    let opus = Settings { model: Some(OPUS), effort: Some(Effort::Unknown), ..Settings::default() };
    assert_eq!(newer.takes(Some(&catalog), &opus), Err(NotOffered::Effort));
    assert_eq!(newer.takes(Some(&catalog), &setting(Some(Effort::Unknown), None)), Err(NotOffered::Effort));
    assert_eq!(newer.takes(Some(&catalog), &setting(None, Some(newer_mode))), Err(NotOffered::Mode));
}

#[test]
fn a_model_offered_is_called_by_its_label_and_any_other_has_none() {
    let (_, models) = described();

    assert_eq!(models.label(&HAIKU).as_deref(), Some("Haiku"));
    assert_eq!(models.label(&ModelName::named("claude-opus-5-5")), None);
}

#[test]
fn the_catalog_names_the_alias_and_the_pin_and_prefers_a_separate_offer_for_the_pin() {
    let pin = ModelName::named("claude-opus-5-5");
    let mut opus = offer("opus", "Opus", &[Effort::High], Effort::High);
    opus.resolved_model = Some(pin.clone());
    let mut models = ModelCatalog { offered: vec![opus], default_model: None };
    assert_eq!(models.label(&OPUS).as_deref(), Some("Opus"));
    assert_eq!(models.label(&pin).as_deref(), Some("Opus 5.5"));
    assert_eq!(models.resolved_label(&OPUS), models.label(&pin));
    assert_eq!(models.resolved_label(&pin), None);

    models.offered.push(offer("claude-opus-5-5", "Claude Opus 5.5", &[Effort::Medium], Effort::Medium));
    let choices: Vec<_> = models.selectors().map(|(id, o)| (o.label_for(id), o.default_effort.clone())).collect();
    assert_eq!(choices, [("Opus".into(), Some(Effort::High)), ("Claude Opus 5.5".into(), Some(Effort::Medium))]);
    assert_eq!(models.resolved_label(&OPUS).as_deref(), Some("Claude Opus 5.5"));
}

/// When the catalog names no model that's offered, a chat starts on the first one offered, at its default effort.
#[test]
fn a_chat_starts_on_the_model_its_catalog_names_at_its_default_effort() {
    let (agent, mut models) = described();
    let starts = Settings {
        model: Some(OPUS),
        mode: Some(crate::fixtures::full_access()),
        effort: Some(Effort::High),
        ..Settings::default()
    };
    assert_eq!(agent.defaults(Some(&models)), starts);
    assert_eq!(agent.defaults(None), Settings { mode: Some(crate::fixtures::full_access()), ..Settings::default() });

    models.default_model = Some(ModelName::named("not-offered"));
    models.offered.reverse();
    assert_eq!(
        (agent.defaults(Some(&models)).model, agent.defaults(Some(&models)).effort),
        (Some(HAIKU), Some(Effort::Low)),
        "the first"
    );
}

#[test]
fn a_model_that_isnt_offered_takes_every_level_an_offered_one_does() {
    let (_, models) = described();
    let full_id = ModelName::named("claude-opus-5-5");

    assert_eq!(models.efforts_for(&full_id), [Effort::Low, Effort::High]);
    assert_eq!(models.effort_for_choice(&full_id, None), Effort::High);
    assert_eq!(models.efforts_for(&HAIKU), [Effort::Low], "an offered one takes its levels");
}

#[test]
fn it_compacts_when_asked_only_if_its_claims_say() {
    let (mut agent, _) = described();
    assert!(agent.compacts());

    agent.capabilities.context.compaction = None;

    assert!(!agent.compacts());
}

/// What a newer hub adds is in the compatibility tests.
#[test]
fn on_the_wire_it_reads_as_it_was_written() {
    let (agent, _) = described();
    let wire = serde_json::to_value(&agent).unwrap();
    assert_eq!(
        wire,
        json!({ "kind": "claude", "name": "Agent", "usage_heading": "Agent usage", "capabilities": wire["capabilities"] })
    );
    assert_eq!(wire["capabilities"]["settings"]["models"], json!({}));
    assert_eq!(serde_json::from_value::<AgentDescription>(wire).unwrap(), agent);
}

#[test]
fn a_login_reads_as_it_was_written_and_one_that_doesnt_say_how_long_it_lasts_still_reads() {
    let login = LoginDescription { made_with: "agent make-token".to_string(), lasts_ms: Some(86_400_000) };
    let (base, _) = described();
    let agent = AgentDescription { login: Some(login.clone()), ..base };

    let wire = serde_json::to_value(&agent).unwrap();
    assert_eq!(wire["login"], json!({ "made_with": "agent make-token", "lasts_ms": 86_400_000 }));
    assert_eq!(serde_json::from_value::<AgentDescription>(wire).unwrap().login, Some(login));

    let unsaid: LoginDescription = serde_json::from_value(json!({ "made_with": "agent make-token" })).unwrap();
    assert_eq!(unsaid.lasts_ms, None);
}
