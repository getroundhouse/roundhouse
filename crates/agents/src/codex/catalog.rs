use std::collections::HashSet;
use std::path::Path;

use protocol::capability::settings::{Effort, EffortOffer, Input, ModelCatalog, ModelOffer, ServiceTier, Stage};
use protocol::model::ModelName;
use serde::Deserialize;
use serde_json::json;

use crate::{AgentError, AgentOptions};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    data: Vec<NativeModel>,
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeModel {
    model: ModelName,
    display_name: String,
    description: Option<String>,
    supported_reasoning_efforts: Vec<Reasoning>,
    default_reasoning_effort: Option<Effort>,
    is_default: bool,
    hidden: bool,
    #[serde(default)]
    input_modalities: Vec<String>,
    #[serde(default, deserialize_with = "ServiceTier::read_codex")]
    service_tiers: Vec<ServiceTier>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reasoning {
    reasoning_effort: Effort,
    display_name: Option<String>,
}

impl NativeModel {
    fn offer(self) -> ModelOffer {
        let efforts: Vec<_> = self
            .supported_reasoning_efforts
            .into_iter()
            .filter(|r| r.reasoning_effort.as_str().is_some())
            .map(|r| match r.display_name {
                Some(label) => EffortOffer::Named { id: r.reasoning_effort, label },
                None => EffortOffer::Id(r.reasoning_effort),
            })
            .collect();
        let default_effort = self.default_reasoning_effort.filter(|e| efforts.iter().any(|offered| offered.id() == e));
        let inputs = self
            .input_modalities
            .iter()
            .filter_map(|s| match s.as_str() {
                "image" => Some(Input::Images),
                "audio" => Some(Input::Audio),
                _ => None,
            })
            .collect();
        ModelOffer {
            model: self.model,
            label: self.display_name,
            description: self.description,
            model_provider: None,
            efforts,
            default_effort,
            resolved_model: None,
            speed_info: None,
            speeds: Vec::new(),
            inputs,
            context_tokens: None,
            price: None,
            stage: Stage::Current,
        }
        .with_codex_tiers(self.service_tiers)
    }
}

pub async fn models_for(options: &AgentOptions, cwd: &Path) -> Result<ModelCatalog, AgentError> {
    match models_for_until(options, cwd, std::future::pending::<std::convert::Infallible>()).await {
        Ok(result) => result,
        Err(never) => match never {},
    }
}

/// Like [`models_for`], stopping early when `stop` resolves and awaiting full CLI process exit before returning.
pub async fn models_for_until<T>(
    options: &AgentOptions,
    cwd: &Path,
    stop: impl std::future::Future<Output = T>,
) -> Result<Result<ModelCatalog, AgentError>, T> {
    let mut stop = std::pin::pin!(stop);
    let open = super::one_off::open_uninitialized(options, cwd);
    let process = tokio::select! {
        biased;
        stopped = &mut stop => return Err(stopped),
        opened = open => match opened {
            Ok(process) => process,
            Err(error) => return Ok(Err(error)),
        },
    };
    let query = async {
        super::launch::initialize(&process.shared).await?;
        read(&process.shared.rpc).await
    };
    let outcome = tokio::select! {
        biased;
        stopped = &mut stop => Err(stopped),
        result = query => Ok(result),
    };
    process.shared.run.stop().await;
    outcome
}

async fn read(rpc: &super::rpc::Rpc) -> Result<ModelCatalog, AgentError> {
    let mut catalog = ModelCatalog::default();
    let mut seen = HashSet::new();
    let mut cursor = None;
    loop {
        let reply = rpc.ask("model/list", json!({"cursor":cursor,"includeHidden":false})).await?;
        let page: Page = serde_json::from_value(reply)?;
        for model in page.data.into_iter().filter(|m| !m.hidden) {
            if model.is_default {
                catalog.default_model = Some(model.model.clone());
            }
            catalog.offered.push(model.offer());
        }
        let Some(next) = page.next_cursor else { return Ok(catalog) };
        if !seen.insert(next.clone()) {
            return Err(AgentError::Failed("Codex repeated a model/list cursor".into()));
        }
        cursor = Some(next);
    }
}

#[test]
fn service_tiers_are_scoped_to_the_model_and_keep_new_ids_and_names() {
    let page: Page = serde_json::from_value(json!({"data": [
        {"model":"a", "displayName":"A", "isDefault":true, "hidden":false, "supportedReasoningEfforts":[],
         "serviceTiers":[{"id":"priority","name":"Fast"}, {"id":"no-label"}, {"id":"new-tier","name":"Express"}]},
        {"model":"b", "displayName":"B", "isDefault":false, "hidden":false, "supportedReasoningEfforts":[], "serviceTiers":null}
    ]}))
    .unwrap();
    let models = page.data.into_iter().map(NativeModel::offer).collect::<Vec<_>>();
    let labels = &models[0].speed_info.as_ref().unwrap().labels;
    assert_eq!(labels[1].id.id(), Some("new-tier"));
    assert_eq!(labels[1].name, "Express");
    assert!(models[1].speeds.is_empty());
}
