use protocol::capability::settings::{Effort, EffortOffer, Input, ModelCatalog, ModelOffer, Speed, Stage};
use protocol::client::HubNotice;
use protocol::model::{
    ModelList, ModelListKey, ModelLookup, ModelName, ModelService, Observation, ObservationKey, Observed, RecordKey,
    Records, Rev,
};

use crate::keeps_its_form;

fn key() -> ModelListKey {
    ModelListKey::Preflight {
        agent: protocol::model::AgentKind::Codex,
        provider: "local".into(),
        account: None,
        cli_version: None,
    }
}

fn catalog() -> ModelCatalog {
    let offer = ModelOffer {
        model: ModelName::named("orchard"),
        label: "Orchard".into(),
        description: None,
        model_provider: None,
        efforts: vec![
            EffortOffer::Id(Effort::Low),
            EffortOffer::Named { id: Effort::parse("deep").unwrap(), label: "Deep".into() },
        ],
        default_effort: Some(Effort::Low),
        resolved_model: None,
        speed_info: None,
        speeds: Vec::new(),
        inputs: Vec::new(),
        context_tokens: None,
        price: None,
        stage: Stage::Current,
        credit_plans: Vec::new(),
    };
    ModelCatalog { offered: vec![offer], default_model: Some(ModelName::named("orchard")) }
}

fn list() -> ModelList {
    ModelList { key: key(), lookup: ModelLookup::Answered, rev: Rev::new(9) }
}

const KEY: &str = r#""source":"preflight","agent":"codex","provider":"local","account":null"#;
const CATALOG: &str = r#""catalog":{"offered":[{"model":"orchard","label":"Orchard","efforts":["low",{"id":"deep","label":"Deep"}],"default_effort":"low","speeds":[],"inputs":[],"stage":"current"}],"default_model":"orchard"}"#;

/// A worker can be older than the hub it lists models for.
#[test]
fn an_offer_from_before_credit_plans_reads_as_having_none() {
    #[rrpc::message]
    struct OlderOffer {
        #[n(1)]
        model: ModelName,
        #[n(2)]
        label: String,
        #[n(5)]
        efforts: Vec<EffortOffer>,
        #[n(6)]
        default_effort: Option<Effort>,
        #[n(7)]
        speeds: Vec<Speed>,
        #[n(8)]
        inputs: Vec<Input>,
        #[n(11)]
        stage: Stage,
    }
    let offer = catalog().offered.remove(0);
    let ModelOffer { model, label, efforts, default_effort, speeds, inputs, stage, .. } = offer.clone();
    let older = OlderOffer { model, label, efforts, default_effort, speeds, inputs, stage };

    assert_eq!(rrpc::decode(&rrpc::encode(older).unwrap()), Ok(offer));
}

#[test]
fn a_list_keeps_its_form_as_a_notice_and_a_removal() {
    let record = format!(r#"{KEY},"lookup":{{"state":"answered"}},"rev":9"#);
    let filled = format!(r#"{{"notice":"model_list",{KEY},{CATALOG},"lookup":{{"state":"answered"}},"rev":9}}"#);

    keeps_its_form(&HubNotice::ModelList(list()), &format!(r#"{{"notice":"model_list",{record}}}"#));
    let removed = HubNotice::Removed { record: RecordKey::ModelList(key()), rev: Rev::new(10) };
    keeps_its_form(&removed, &format!(r#"{{"notice":"removed","record":{{"kind":"model_list",{KEY}}},"rev":10}}"#));
    let failed = ModelList { lookup: ModelLookup::Failed { message: "logged out".into() }, ..list() };
    keeps_its_form(&failed, &format!(r#"{{{KEY},"lookup":{{"state":"failed","message":"logged out"}},"rev":9}}"#));
    assert_eq!(serde_json::from_str::<HubNotice>(&filled).unwrap(), HubNotice::ModelList(list()));
}

#[test]
fn a_catalog_keeps_its_form_as_an_observation_and_its_removal() {
    let catalog = Observed::AsOf { value: catalog(), as_of_ms: 1_795_230_000_000 };
    let copy = HubNotice::Observation(Observation::ModelCatalog { list: key(), catalog, rev: Rev::new(5) });
    let gone =
        HubNotice::ObservationRemoved { observation: ObservationKey::ModelCatalog { list: key() }, rev: Rev::new(6) };
    let catalog = &CATALOG["\"catalog\":".len()..];

    keeps_its_form(
        &copy,
        &format!(
            r#"{{"notice":"observation","kind":"model_catalog","list":{{{KEY}}},"catalog":{{"freshness":"as_of","value":{catalog},"as_of_ms":1795230000000}},"rev":5}}"#
        ),
    );
    keeps_its_form(
        &gone,
        &format!(
            r#"{{"notice":"observation_removed","observation":{{"kind":"model_catalog","list":{{{KEY}}}}},"rev":6}}"#
        ),
    );
}

#[test]
fn a_list_of_records_reads_without_them_and_a_newer_state_reads_as_unknown() {
    let before: Records =
        serde_json::from_str(r#"{"repos":[],"workspaces":[],"sessions":[],"comments":[],"rev":4}"#).unwrap();
    let newer: ModelList =
        serde_json::from_str(&format!(r#"{{{KEY},"catalog":null,"lookup":{{"state":"queued"}},"rev":9}}"#)).unwrap();

    assert_eq!(before.model_lists, Vec::new());
    assert!(!serde_json::to_string(&before).unwrap().contains("model_lists"));
    assert_eq!(newer.lookup, ModelLookup::Unknown);
}

#[test]
fn a_static_list_key_keeps_its_form_on_the_wire() {
    let key = ModelListKey::Static { agent: protocol::model::AgentKind::Claude };
    keeps_its_form(&key, r#"{"source":"static","agent":"claude"}"#);
}

#[test]
fn a_direct_list_keeps_its_form_on_the_feed_and_requires_an_account() {
    let key = ModelListKey::Direct {
        agent: protocol::model::AgentKind::Codex,
        service: ModelService::OpenAi,
        account: "plan".into(),
    };
    let fields = r#""source":"direct","agent":"codex","service":"open_ai","account":"plan""#;
    keeps_its_form(&key, &format!("{{{fields}}}"));
    let list = ModelList { key: key.clone(), ..list() };
    keeps_its_form(&list, &format!(r#"{{{fields},"lookup":{{"state":"answered"}},"rev":9}}"#));
    let gone =
        HubNotice::ObservationRemoved { observation: ObservationKey::ModelCatalog { list: key }, rev: Rev::new(6) };
    keeps_its_form(
        &gone,
        &format!(
            r#"{{"notice":"observation_removed","observation":{{"kind":"model_catalog","list":{{{fields}}}}},"rev":6}}"#
        ),
    );
    let missing = fields.replace(r#""account":"plan""#, r#""account":null"#);
    assert!(serde_json::from_str::<ModelListKey>(&format!("{{{missing}}}")).is_err());
}
