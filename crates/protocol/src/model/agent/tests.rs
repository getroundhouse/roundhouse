use serde_json::json;

use super::*;
use crate::capability::approvals::{ApprovalMode, ModeChoice, Modes, Unasked};
use crate::capability::settings::{Effort, ModelCatalog, ModelOffer, Models, Settings};
use crate::fixtures::offer;

const OPUS: ModelName = ModelName::named("opus");
const SONNET: ModelName = ModelName::named("sonnet");
const HAIKU: ModelName = ModelName::named("haiku");

/// An agent offered Opus at two levels and Haiku at one, starting a chat on Opus at High, with plan mode as well as
/// full access, which compacts when asked.
fn described() -> AgentDescription {
    let mut claims = crate::capability::Capabilities::default();
    claims.approvals.modes = Some(crate::fixtures::modes());
    claims.settings.effort = Some(crate::capability::Claimed {});
    let offered = vec![
        offer("opus", "Opus", &[Effort::Low, Effort::High], Effort::High),
        offer("haiku", "Haiku", &[Effort::Low], Effort::Low),
    ];
    claims.settings.models = Some(Models::Static(ModelCatalog { offered, default_model: Some(OPUS) }));
    claims.context.compaction =
        Some(crate::capability::context::Compaction { keeping: crate::capability::context::Keeping::Read });
    AgentDescription {
        sign_in: None,
        capabilities: claims,
        kind: AgentKind::Claude,
        name: "Agent".to_string(),
        managed_version: None,
        usage_heading: "Agent usage".to_string(),
        login: None,
    }
}

fn setting(effort: Option<Effort>, mode: Option<ApprovalMode>) -> Settings {
    Settings { model: Some(ModelName::named("claude-opus-5-5")), mode, effort, ..Settings::default() }
}

#[test]
fn a_chat_is_given_only_an_effort_and_a_mode_its_agent_is_offered_and_any_model() {
    let agent = described();
    let plan = crate::fixtures::plan_mode();

    assert_eq!(agent.takes(&setting(Some(Effort::High), Some(plan))), Ok(()));
    assert_eq!(agent.takes(&Settings::default()), Ok(()), "nothing to change");
    assert_eq!(agent.takes(&setting(Some(Effort::Max), None)), Err(NotOffered::Effort));
    assert_eq!(agent.takes(&setting(Some(Effort::Unknown), None)), Err(NotOffered::Effort));
    let haiku_high = Settings { model: Some(HAIKU), effort: Some(Effort::High), ..Settings::default() };
    assert_eq!(agent.takes(&haiku_high), Err(NotOffered::Effort), "a level only another model is offered");
    let asks_first = ApprovalMode { unasked: Unasked::Reads, plan: false, ..plan };
    assert_eq!(agent.takes(&setting(None, Some(asks_first))), Err(NotOffered::Mode), "one it doesn't offer");
    let mut planless = described();
    planless.capabilities.approvals.modes.as_mut().unwrap().others.clear();
    assert_eq!(planless.takes(&setting(None, Some(plan))), Err(NotOffered::Mode));
    assert_eq!(planless.modes(), [crate::fixtures::full_access()]);
    assert_eq!(described().default_mode(), Some(crate::fixtures::full_access()));
    let speedy = Settings { speed: Some(crate::capability::settings::Speed::Fast), ..Settings::default() };
    assert_eq!(agent.takes(&speedy), Err(NotOffered::Settings), "a setting it doesn't claim");
}

/// Claude offered Opus at five levels, starting a chat on it at Extra high, Sonnet at the same five, starting at High,
/// and Haiku with no effort, in full access with plan mode as well.
fn offering_three() -> AgentDescription {
    let efforts = [Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh, Effort::Max];
    let no_effort =
        ModelOffer { efforts: Vec::new(), default_effort: None, ..offer("haiku", "Haiku", &[], Effort::Low) };
    let offered = vec![
        offer("opus", "Opus", &efforts, Effort::Xhigh),
        offer("sonnet", "Sonnet", &efforts, Effort::High),
        no_effort,
    ];
    let mut claude = crate::fixtures::claude();
    claude.capabilities.settings.models = Some(Models::Static(ModelCatalog { offered, default_model: Some(OPUS) }));
    claude
}

#[test]
fn a_model_an_effort_or_a_mode_the_agent_doesnt_offer_is_refused_in_words_that_say_what_it_offers() {
    let claude = offering_three();
    let mut planless = offering_three();
    planless.capabilities.approvals.modes.as_mut().unwrap().others.clear();
    let mut codex = AgentDescription { kind: AgentKind::Codex, ..offering_three() };
    codex.capabilities.settings.models = Some(Models::Discoverable { direct: None });
    let asks_first = ApprovalMode { unasked: Unasked::Reads, ..crate::fixtures::full_access() };
    let mut starts_asking = offering_three();
    starts_asking.capabilities.approvals.modes = Some(Modes { default: asks_first, others: Vec::new() });
    let turbo = Effort::parse("turbo").unwrap();

    let refused = [
        (&claude, Some(ModelName::named("opus-4")), None, None),
        (&claude, None, Some(turbo), None),
        (&claude, Some(HAIKU), Some(Effort::High), None),
        (&planless, None, None, Some(ModeChoice::Plan)),
        (&codex, Some(OPUS), None, None),
        (&claude, None, None, Some(ModeChoice::Unknown)),
        (&claude, Some(SONNET), Some(Effort::Unknown), None),
        (&starts_asking, None, None, Some(ModeChoice::Plan)),
        (&described(), Some(ModelName::named("opus-4")), None, None),
        (&described(), Some(HAIKU), Some(Effort::Max), None),
    ]
    .map(|(agent, model, effort, mode)| agent.settings_for(model, effort, mode).unwrap_err().to_string());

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
    let claude = offering_three();
    let named = |model, effort, mode| claude.settings_for(model, effort, mode).unwrap();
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
            claude.defaults(),
            settings(SONNET, Effort::High, claude.default_mode()),
            settings(OPUS, Effort::Low, Some(plan)),
            settings(HAIKU, Effort::Unset, Some(crate::fixtures::full_access())),
        ]
    );
    for each in &chosen {
        assert_eq!(claude.takes(each), Ok(()), "{each:?}");
    }
}

#[test]
fn a_level_or_a_mode_from_a_newer_peer_is_never_taken_even_if_offered() {
    let newer_mode = ApprovalMode { unasked: Unasked::Unknown, ..crate::fixtures::full_access() };
    let mut newer = described();
    newer.capabilities.approvals.modes.as_mut().unwrap().others.push(newer_mode);
    let newer_level = offer("opus", "Opus", &[Effort::Unknown], Effort::Unknown);
    newer.capabilities.settings.models =
        Some(Models::Static(ModelCatalog { offered: vec![newer_level], default_model: None }));

    let opus = Settings { model: Some(OPUS), effort: Some(Effort::Unknown), ..Settings::default() };
    assert_eq!(newer.takes(&opus), Err(NotOffered::Effort));
    assert_eq!(newer.takes(&setting(Some(Effort::Unknown), None)), Err(NotOffered::Effort));
    assert_eq!(newer.takes(&setting(None, Some(newer_mode))), Err(NotOffered::Mode));
}

#[test]
fn a_model_offered_is_called_by_its_label_and_any_other_has_none() {
    let agent = described();

    assert_eq!(agent.label(&HAIKU), Some("Haiku"));
    assert_eq!(agent.label(&ModelName::named("claude-opus-5-5")), None);
}

/// When the claims name no model that's offered, a chat starts on the first one offered, at its default effort.
#[test]
fn a_chat_starts_on_the_model_its_claims_name_at_its_default_effort() {
    let agent = described();
    let starts = Settings {
        model: Some(OPUS),
        mode: Some(crate::fixtures::full_access()),
        effort: Some(Effort::High),
        ..Settings::default()
    };
    assert_eq!(agent.defaults(), starts);

    let mut unnamed = described();
    let Some(Models::Static(catalog)) = &mut unnamed.capabilities.settings.models else { panic!("static") };
    catalog.default_model = Some(ModelName::named("not-offered"));
    catalog.offered.reverse();
    assert_eq!((unnamed.defaults().model, unnamed.defaults().effort), (Some(HAIKU), Some(Effort::Low)), "the first");
}

#[test]
fn a_kind_that_discovers_its_models_starts_a_chat_on_the_catalogs_default() {
    let mut discovers = described();
    discovers.capabilities.settings.models = Some(Models::Discoverable { direct: None });
    assert!(discovers.models().is_empty());
    assert_eq!(discovers.defaults(), Settings { mode: Some(crate::fixtures::full_access()), ..Settings::default() });

    let offered = vec![
        offer("orchard", "Orchard", &[Effort::Low], Effort::Low),
        offer("meadow", "Meadow", &[Effort::Medium], Effort::Medium),
    ];
    let catalog = ModelCatalog { offered, default_model: Some(ModelName::named("meadow")) };
    let there = discovers.with_catalog(catalog);

    assert!(!there.discovers_models());
    assert_eq!(
        (there.defaults().model, there.defaults().effort),
        (Some(ModelName::named("meadow")), Some(Effort::Medium))
    );
}

#[test]
fn a_model_that_isnt_offered_takes_every_level_an_offered_one_does() {
    let agent = described();
    let full_id = ModelName::named("claude-opus-5-5");

    assert_eq!(agent.efforts_for(&full_id), [Effort::Low, Effort::High]);
    assert_eq!(agent.effort_for_choice(&full_id, None), Effort::High);
    assert_eq!(agent.efforts_for(&HAIKU), [Effort::Low], "an offered one takes its levels");
}

#[test]
fn it_compacts_when_asked_only_if_its_claims_say() {
    let mut agent = described();
    assert!(agent.compacts());

    agent.capabilities.context.compaction = None;

    assert!(!agent.compacts());
}

/// What a newer hub adds is in the compatibility tests.
#[test]
fn on_the_wire_it_reads_as_it_was_written() {
    let agent = described();
    let wire = serde_json::to_value(&agent).unwrap();
    assert_eq!(
        wire,
        json!({ "kind": "claude", "name": "Agent", "usage_heading": "Agent usage", "capabilities": wire["capabilities"] })
    );
    assert_eq!(wire["capabilities"]["settings"]["models"]["default_model"], "opus");
    assert_eq!(serde_json::from_value::<AgentDescription>(wire).unwrap(), agent);
}

#[test]
fn a_login_reads_as_it_was_written_and_one_that_doesnt_say_how_long_it_lasts_still_reads() {
    let login = LoginDescription { made_with: "agent make-token".to_string(), lasts_ms: Some(86_400_000) };
    let agent = AgentDescription { login: Some(login.clone()), ..described() };

    let wire = serde_json::to_value(&agent).unwrap();
    assert_eq!(wire["login"], json!({ "made_with": "agent make-token", "lasts_ms": 86_400_000 }));
    assert_eq!(serde_json::from_value::<AgentDescription>(wire).unwrap().login, Some(login));

    let unsaid: LoginDescription = serde_json::from_value(json!({ "made_with": "agent make-token" })).unwrap();
    assert_eq!(unsaid.lasts_ms, None);
}
