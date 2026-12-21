use rrpc::Apply as _;

use super::{
    AgentAvailability, AgentDefault, AvailabilityStatus, Catalog, Change, Choices, DefaultLogin, Entry, Resolved,
};
use crate::capability::approvals::{ApprovalMode, Sandbox};
use crate::capability::context::CacheKind;
use crate::capability::settings::{Effort, ModelCatalog};
use crate::capability::{Capabilities, Claimed, asking};
use crate::model::{
    AccountSource, AgentDescription, AgentKind, ModelListKey, ModelName, ModelService, ProviderName, Rev,
};

fn described(kind: AgentKind) -> AgentDescription {
    let mut description = crate::fixtures::claude();
    description.kind = kind;
    description
}

fn non_empty_catalog(model: &'static str) -> ModelCatalog {
    let offer = crate::fixtures::offer(model, model, &[Effort::Low, Effort::High], Effort::High);
    ModelCatalog { offered: vec![offer], default_model: Some(ModelName::named(model)) }
}

fn preflight_entry(
    provider: &ProviderName,
    account: Option<&str>,
    cli_version: Option<&str>,
    choices: Choices,
) -> Entry {
    Entry {
        key: ModelListKey::Preflight {
            agent: AgentKind::Codex,
            provider: provider.clone(),
            account: account.map(Into::into),
            cli_version: cli_version.map(|v| serde_json::from_str(&format!("\"{v}\"")).unwrap()),
        },
        choices,
    }
}

#[test]
fn a_bad_catalog_change_cannot_partially_replace_an_offer() {
    let key =
        ModelListKey::Direct { agent: AgentKind::Codex, service: ModelService::OpenAi, account: "personal".into() };
    let entry = Entry { key: key.clone(), choices: Choices::Ready(ModelCatalog::default()) };
    let default = AgentDefault { agent: AgentKind::Codex, login: DefaultLogin::Account("personal".into()) };
    let claude = crate::fixtures::claude();
    let initial = Catalog {
        preferences: None,
        through: Rev::new(4),
        agents: vec![claude.clone()],
        entries: vec![entry.clone()],
        defaults: vec![default.clone()],
        availability: None,
    };
    initial.validate(4).unwrap();
    let dup = AgentAvailability {
        agent: AgentKind::Codex,
        provider: ProviderName::from("local"),
        status: AvailabilityStatus::Available,
    };
    let blank =
        || Change { preferences: None, put: vec![], remove: vec![], defaults: None, agents: None, availability: None };

    for change in [
        Change { put: vec![entry.clone(), entry.clone()], ..blank() },
        Change { put: vec![entry], remove: vec![key.clone()], ..blank() },
        Change { remove: vec![key.clone(), key], ..blank() },
        Change { defaults: Some(vec![default.clone(), default]), ..blank() },
        Change { agents: Some(vec![claude.clone(), claude]), ..blank() },
        Change { availability: Some(vec![dup.clone(), dup]), ..blank() },
    ] {
        let mut current = initial.clone();
        assert_eq!(current.apply(change, 5), Err(rrpc::Error::Malformed));
        assert_eq!(current, initial);
    }
}

#[test]
fn catalog_resolves_static_direct_and_preflight_entries_uniformly() {
    let (local, cloud) = (ProviderName::from("local"), ProviderName::from("microsandbox"));
    let (claude, codex, antigravity) =
        (crate::fixtures::claude(), described(AgentKind::Codex), described(AgentKind::Antigravity));
    let (claude_models, codex_models) = (crate::fixtures::claude_models(), non_empty_catalog("gpt-5"));
    let static_claude = Entry {
        key: ModelListKey::Static { agent: AgentKind::Claude },
        choices: Choices::Ready(claude_models.clone()),
    };
    let direct = Entry {
        key: ModelListKey::Direct { agent: AgentKind::Codex, service: ModelService::OpenAi, account: "plan".into() },
        choices: Choices::Ready(codex_models.clone()),
    };
    let ambient = preflight_entry(&local, None, Some("0.170.0"), Choices::Refreshing { previous: None });
    let failed = Choices::Failed { message: "logged out".into(), previous: None };
    let cloud_failed = preflight_entry(&cloud, Some("api-key"), None, failed);
    let empty = preflight_entry(&local, Some("empty"), None, Choices::Ready(ModelCatalog::default()));
    let future = described(AgentKind::Unknown);
    let catalog = Catalog {
        preferences: None,
        through: Rev::new(3),
        agents: vec![claude.clone(), codex.clone(), antigravity.clone(), future.clone(), future],
        entries: vec![static_claude.clone(), direct.clone(), ambient.clone(), cloud_failed.clone(), empty.clone()],
        defaults: vec![
            AgentDefault { agent: AgentKind::Codex, login: DefaultLogin::Account("plan".into()) },
            AgentDefault { agent: AgentKind::Antigravity, login: DefaultLogin::Unavailable("expired".into()) },
            AgentDefault { agent: AgentKind::Unknown, login: DefaultLogin::Ambient },
            AgentDefault { agent: AgentKind::Unknown, login: DefaultLogin::Unknown },
        ],
        availability: None,
    };
    catalog.validate(3).unwrap();

    assert!(!static_claude.key.is_refreshable() && direct.key.is_refreshable() && ambient.key.is_refreshable());
    let expected_claude = Resolved::Ready { agent: &claude, models: &claude_models, entry: &static_claude };
    let expected_codex = Resolved::Ready { agent: &codex, models: &codex_models, entry: &direct };
    assert_eq!(catalog.for_new_chat(AgentKind::Claude, &local), expected_claude);
    assert_eq!(catalog.for_new_chat(AgentKind::Codex, &local), expected_codex);
    assert_eq!(catalog.for_new_chat(AgentKind::Codex, &cloud), expected_codex);
    let unavailable = Resolved::Unavailable { agent: &antigravity, reason: "expired" };
    assert_eq!(catalog.for_new_chat(AgentKind::Antigravity, &local), unavailable);
    assert_eq!(catalog.for_new_chat(AgentKind::Unknown, &local), Resolved::Missing);

    let mut session = crate::fixtures::session("s1");
    session.agent = AgentKind::Codex;
    assert_eq!(catalog.for_session(&session, &local), expected_codex);
    session.account_source = Some(AccountSource::Ambient);
    assert_eq!(catalog.for_session(&session, &local), Resolved::Loading { agent: &codex, entry: &ambient });
    assert_eq!(catalog.for_session(&session, &cloud), Resolved::Missing);
    session.account_source = Some(AccountSource::Hub);
    session.account = Some("api-key".into());
    let cloud_err = Resolved::Failed { agent: &codex, entry: &cloud_failed, message: "logged out" };
    assert_eq!(catalog.for_session(&session, &cloud), cloud_err);
    session.account = Some("empty".into());
    assert_eq!(catalog.for_session(&session, &local), Resolved::Empty { agent: &codex, entry: &empty });
}

#[test]
fn all_models_combines_alias_efforts_but_keeps_each_versions_own_choices() {
    let models = |version, effort: Effort| {
        let mut opus = crate::fixtures::offer("opus", "Opus", std::slice::from_ref(&effort), effort.clone());
        opus.resolved_model = Some(ModelName::named(version));
        ModelCatalog { offered: vec![opus], default_model: None }
    };
    let login = |provider: &str, choices| Entry {
        key: ModelListKey::Preflight {
            agent: AgentKind::Claude,
            provider: provider.into(),
            account: None,
            cli_version: None,
        },
        choices,
    };
    let first = models("claude-opus-5-5", Effort::Medium);
    let second = models("claude-opus-5-6", Effort::High);
    let catalog = Catalog {
        through: Rev::default(),
        preferences: None,
        defaults: vec![],
        agents: vec![crate::fixtures::claude(), described(AgentKind::Unknown), described(AgentKind::Codex)],
        entries: vec![
            login("first", Choices::Ready(first)),
            login("second", Choices::Refreshing { previous: Some(second) }),
            preflight_entry(&"local".into(), None, None, Choices::Ready(non_empty_catalog("opus"))),
        ],
        availability: None,
    };

    let all: Vec<_> = catalog.all_models().collect();
    let [(claude, list), (codex, other)] = all.as_slice() else { panic!("{all:?}") };
    assert_eq!((claude.kind, codex.kind), (AgentKind::Claude, AgentKind::Codex));
    let alias = ModelName::named("opus");
    assert_eq!(list.offered.len(), 3);
    assert_eq!(list.resolved_label(&alias), None);
    assert_eq!(list.efforts_for(&alias), [Effort::Medium, Effort::High]);
    assert_eq!(list.efforts_for(&ModelName::named("claude-opus-5-5")), [Effort::Medium]);
    assert_eq!(list.efforts_for(&ModelName::named("claude-opus-5-6")), [Effort::High]);
    assert_eq!(other.offered, non_empty_catalog("opus").offered);
}

#[test]
fn all_models_includes_speeds_from_other_logins_without_changing_the_default_logins_offer() {
    use crate::capability::settings::{ServiceTier, Speed};

    let fast = ServiceTier { id: Speed::from("priority".to_owned()), name: "Fast".into() };
    let ultra = ServiceTier { id: Speed::from("ultrafast".to_owned()), name: "Ultra fast".into() };
    let account = |name: &str, tiers| {
        let sol = crate::fixtures::offer("sol", "Sol", &[Effort::High], Effort::High).with_codex_tiers(tiers);
        Entry {
            key: ModelListKey::Direct { agent: AgentKind::Codex, service: ModelService::OpenAi, account: name.into() },
            choices: Choices::Ready(ModelCatalog { offered: vec![sol], default_model: None }),
        }
    };
    let catalog = Catalog {
        through: Rev::default(),
        preferences: None,
        defaults: vec![AgentDefault { agent: AgentKind::Codex, login: DefaultLogin::Account("first".into()) }],
        agents: vec![described(AgentKind::Codex)],
        entries: vec![account("first", vec![fast.clone()]), account("second", vec![fast.clone(), ultra.clone()])],
        availability: None,
    };

    let (_, all) = catalog.all_models().next().unwrap();
    let [sol] = all.offered.as_slice() else { panic!("{all:?}") };
    assert_eq!(sol.efforts.len(), 1);
    assert_eq!(sol.speeds, [fast.id.clone(), ultra.id.clone()]);
    let info = sol.speed_info.as_ref().unwrap();
    assert_eq!(info.order, [Speed::Standard, fast.id.clone(), ultra.id.clone()]);
    assert_eq!(info.labels, [fast, ultra.clone()]);

    let Resolved::Ready { models, .. } = catalog.for_new_chat(AgentKind::Codex, &"local".into()) else {
        panic!("expected the first login's catalog");
    };
    assert!(!models.offer(&sol.model).unwrap().offers_speed(&ultra.id));
}

#[test]
fn unavailable_choices_round_trip_and_resolve_as_unavailable() {
    let sandbox = ProviderName::from("sandbox");
    let antigravity = described(AgentKind::Antigravity);
    let choices = Choices::Unavailable { reason: "needs a local login".into() };
    let encoded = rrpc::encode(&choices).unwrap();
    assert_eq!(rrpc::decode::<Choices>(&encoded), Ok(choices.clone()));
    assert_eq!(choices.catalog(), None);

    let entry = Entry {
        key: ModelListKey::Preflight {
            agent: AgentKind::Antigravity,
            provider: sandbox.clone(),
            account: None,
            cli_version: None,
        },
        choices,
    };
    let catalog = Catalog {
        preferences: None,
        through: Rev::new(1),
        agents: vec![antigravity.clone()],
        entries: vec![entry],
        defaults: vec![AgentDefault { agent: AgentKind::Antigravity, login: DefaultLogin::Ambient }],
        availability: None,
    };
    let expected = Resolved::Unavailable { agent: &antigravity, reason: "needs a local login" };
    assert_eq!(catalog.for_new_chat(AgentKind::Antigravity, &sandbox), expected);
    let mut session = crate::fixtures::session("s1");
    session.agent = AgentKind::Antigravity;
    session.account_source = Some(AccountSource::Ambient);
    assert_eq!(catalog.for_session(&session, &sandbox), expected);
}

#[test]
fn an_unfamiliar_default_login_decodes_as_unknown() {
    #[rrpc::message]
    enum FutureDefault {
        #[n(9)]
        Delegated,
    }
    let encoded = rrpc::encode(FutureDefault::Delegated).unwrap();
    assert_eq!(rrpc::decode::<DefaultLogin>(&encoded), Ok(DefaultLogin::Unknown));
}

#[test]
fn a_new_effort_offer_and_cache_kind_leave_the_rest_of_the_catalog_readable() {
    // Two agents. Claude claims settings.models (7 -> 1 -> {}) and context.cache (9 -> 9) with a new cache kind.
    // The second agent is unfamiliar.
    let agent_bytes = [
        0x82, 0xa4, 1, 0x82, 1, 0xa0, 2, 0xa2, 7, 0xa1, 1, 0xa0, 9, 0xa1, 9, 0xa1, 1, 0x82, 23, 0xa0, 3, 0x61, b'C', 4,
        0x60, 0xa4, 1, 0x82, 23, 0xa0, 2, 0xa0, 3, 0x61, b'X', 4, 0x60,
    ];
    let agents: Vec<AgentDescription> = rrpc::decode(&agent_bytes).unwrap();
    let [claude, other] = agents.as_slice() else { panic!("{agents:?}") };
    assert_eq!((claude.kind, other.kind), (AgentKind::Claude, AgentKind::Unknown));
    assert_eq!(claude.capabilities.settings.models, Some(Claimed {}));
    assert_eq!(claude.capabilities.context.cache.as_ref().unwrap().kind, CacheKind::Unknown);

    // A ModelCatalog with one model whose efforts (5) include a future offer, a new level, and the known default (6).
    let catalog_bytes = [
        0xa1, 1, 0x81, 0xa7, 1, 0x61, b'm', 2, 0x61, b'M', 5, 0x83, 0x82, 23, 0xa1, 1, 0x81, 0xf4, 0x82, 2, 0xa1, 1,
        0x64, b'd', b'e', b'e', b'p', 0x82, 2, 0xa1, 1, 0x64, b'h', b'i', b'g', b'h', 6, 0x64, b'h', b'i', b'g', b'h',
        7, 0x80, 8, 0x80, 11, 0x82, 1, 0xa0,
    ];
    let catalog: ModelCatalog = rrpc::decode(&catalog_bytes).unwrap();
    assert_eq!(
        catalog.efforts_for(&ModelName::named("m")),
        [Effort::Unknown, Effort::from("deep".to_string()), Effort::High]
    );
    assert_eq!(claude.defaults(Some(&catalog)).effort, Some(Effort::High));
}

#[test]
fn an_unknown_sandbox_stays_a_restriction_and_missing_claims_stay_absent() {
    let mode = [0xa4, 1, 0x82, 3, 0xa0, 2, 0x82, 1, 0xa0, 3, 0x82, 23, 0xa0, 4, 0xf4];
    let mode: ApprovalMode = rrpc::decode(&mode).unwrap();
    assert_eq!(mode.sandbox, Some(Sandbox::Unknown));
    assert!(!mode.is_known());

    // Area 6 claims chat questions (2) and an unfamiliar capability. Area 23 is new too.
    let claims: Capabilities = rrpc::decode(&[0xa2, 6, 0xa2, 2, 0xa0, 23, 0xa0, 23, 0xa0]).unwrap();
    assert!(claims.has(asking::Capability::ChatQuestions));
    assert!(!claims.has(asking::Capability::Questions));
    assert!(claims.settings.models.is_none());
}

#[test]
fn a_catalog_cannot_bypass_model_name_checks() {
    let invalid = rrpc::encode("with space").unwrap();
    assert_eq!(rrpc::decode::<ModelName>(&invalid), Err(rrpc::Error::Malformed));
}

#[test]
fn a_level_uses_the_current_agents_login_and_the_selected_provider() {
    use crate::model_scale::{ModelChoice, ModelPreferences, ScaleLevel, ScaleLevelId};

    let local = ProviderName::from("local");
    let cloud = ProviderName::from("cloud");
    let models = Choices::Ready(non_empty_catalog("orchard"));
    let account = Entry {
        key: ModelListKey::Direct { agent: AgentKind::Codex, service: ModelService::OpenAi, account: "plan".into() },
        choices: models.clone(),
    };
    let pick = |agent, name| ModelChoice { agent, model: ModelName::named(name), effort: Effort::High };
    let choices = vec![pick(AgentKind::Codex, "orchard"), pick(AgentKind::Claude, "opus")];
    let start_level_id = ScaleLevelId(3);
    let prefs = ModelPreferences {
        levels: vec![ScaleLevel { id: start_level_id, choices }],
        rev: Rev::default(),
        custom: true,
        start_level_id,
        speeds: Vec::new(),
    };
    let mut catalog = Catalog {
        through: Rev::new(1),
        agents: vec![described(AgentKind::Codex), crate::fixtures::claude()],
        preferences: Some(prefs),
        entries: vec![
            account,
            preflight_entry(&local, None, None, models),
            Entry {
                key: ModelListKey::Static { agent: AgentKind::Claude },
                choices: Choices::Ready(crate::fixtures::claude_models()),
            },
        ],
        defaults: vec![AgentDefault { agent: AgentKind::Codex, login: DefaultLogin::Ambient }],
        availability: None,
    };
    let mut chat = crate::fixtures::session("chat");
    chat.agent = AgentKind::Codex;
    chat.account_source = Some(AccountSource::Hub);
    chat.account = Some("plan".into());
    assert_eq!(catalog.resolve_level(start_level_id, &cloud, Some(&chat), |_| true).unwrap().agent, AgentKind::Codex);
    assert_eq!(catalog.resolve_level(start_level_id, &cloud, None, |_| true).unwrap().agent, AgentKind::Claude);
    assert_eq!(catalog.resolve_level(start_level_id, &local, None, |_| true).unwrap().agent, AgentKind::Codex);
    assert_eq!(
        catalog.resolve_level(start_level_id, &local, None, |a| a != AgentKind::Codex).unwrap().agent,
        AgentKind::Claude
    );
    catalog.defaults[0].login = DefaultLogin::Unavailable("expired".into());
    assert_eq!(catalog.resolve_level(start_level_id, &local, None, |_| true).unwrap().agent, AgentKind::Claude);
    assert!(catalog.resolve_level(start_level_id, &local, None, |_| false).is_none());
}
