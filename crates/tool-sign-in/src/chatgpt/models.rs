use protocol::capability::settings::{Effort, EffortOffer, Input, ModelCatalog, ModelOffer, ServiceTier, Stage};
use protocol::model::{LoginToken, ModelName};
use serde::Deserialize;
use url::Url;

use super::authorization::RESOURCE;
use crate::fetch::json;
use crate::{Failure, ToolSignIn};

// A catalog includes instructions for each model. One plan returned just under a megabyte.
const LONGEST_CATALOG: usize = 4 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("ChatGPT refused the plan’s access token")]
    AccessRefused,
    #[error("ChatGPT returned an incomplete list of models and reasoning levels")]
    Incomplete,
    #[error(transparent)]
    Request(#[from] Failure),
}

/// The plan's models and reasoning levels, in the order the service offers them.
pub async fn models(http: &ToolSignIn, access: &LoginToken) -> Result<ModelCatalog, ModelError> {
    let url = Url::parse(&format!("{RESOURCE}/models"))
        .map_err(|_| Failure::Unreadable { host: RESOURCE.to_string(), what: "an invalid models address" })?;
    read(http, &url, access).await
}

async fn read(http: &ToolSignIn, url: &Url, access: &LoginToken) -> Result<ModelCatalog, ModelError> {
    let calls = http.calls_for(url).await?;
    let answer = calls.get_bearer(url, access.as_str(), LONGEST_CATALOG).await?;
    if answer.status == 401 {
        return Err(ModelError::AccessRefused);
    }
    if !answer.succeeded() {
        return Err(answer.failure().into());
    }
    json::<Catalog>(&answer).and_then(Catalog::offers).ok_or(ModelError::Incomplete)
}

#[derive(Deserialize)]
struct Catalog {
    models: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(tag = "visibility", rename_all = "snake_case")]
enum Entry {
    List(Model),
    #[serde(other)]
    Hidden,
}

#[derive(Deserialize)]
struct Model {
    slug: ModelName,
    display_name: String,
    description: Option<String>,
    supported_reasoning_levels: Vec<Level>,
    default_reasoning_level: Option<Effort>,
    #[serde(default)]
    input_modalities: Vec<String>,
    #[serde(default, deserialize_with = "ServiceTier::read_codex")]
    service_tiers: Vec<ServiceTier>,
    context_window: Option<u64>,
}

#[derive(Deserialize)]
struct Level {
    effort: Effort,
}

impl Catalog {
    fn offers(self) -> Option<ModelCatalog> {
        let mut catalog = ModelCatalog::default();
        for entry in self.models {
            if let Entry::List(model) = entry {
                catalog.offered.push(model.offer()?);
            }
        }
        Some(catalog)
    }
}

impl Model {
    fn offer(self) -> Option<ModelOffer> {
        let efforts: Vec<_> = self.supported_reasoning_levels.into_iter().map(|l| EffortOffer::Id(l.effort)).collect();
        if self.display_name.trim().is_empty() || efforts.iter().any(|offer| offer.id().as_str().is_none()) {
            return None;
        }
        let default_effort = self.default_reasoning_level;
        if default_effort.as_ref().is_some_and(|id| !efforts.iter().any(|offer| offer.id() == id)) {
            return None;
        }
        let inputs = self
            .input_modalities
            .iter()
            .filter_map(|name| match name.as_str() {
                "image" => Some(Input::Images),
                "audio" => Some(Input::Audio),
                _ => None,
            })
            .collect();
        Some(
            ModelOffer {
                model: self.slug,
                label: self.display_name,
                description: self.description,
                model_provider: None,
                efforts,
                default_effort,
                resolved_model: None,
                speed_info: None,
                speeds: Vec::new(),
                inputs,
                context_tokens: self.context_window,
                price: None,
                stage: Stage::Current,
                credit_plans: Vec::new(),
            }
            .with_codex_tiers(self.service_tiers),
        )
    }
}

#[cfg(test)]
mod tests {
    use http::{Method, Response};
    use http_body_util::Full;
    use hyper::body::Bytes;
    use serde_json::json;
    use tool_server_http::StandIn;

    use super::*;
    use crate::tests::CLIENT;

    async fn request(server: &StandIn) -> Result<ModelCatalog, ModelError> {
        let url = Url::parse(&format!("http://127.0.0.1:{}/v1/models", server.port)).unwrap();
        read(&ToolSignIn::offline(CLIENT), &url, &LoginToken::new("plan-access")).await
    }

    #[tokio::test]
    async fn a_plan_lists_visible_models_in_order_with_their_efforts_and_omits_instructions() {
        let server = StandIn::answering(|ask| {
            assert_eq!(ask.method, Method::GET);
            assert_eq!(ask.path, "/v1/models");
            assert_eq!(ask.header("authorization"), Some("Bearer plan-access"));
            assert!(ask.body.is_empty());
            let reply = json!({"models": [
                {"visibility": "hide"},
                {"visibility": "list", "slug": "plum", "display_name": "Plum", "description": "First",
                 "supported_reasoning_levels": [{"effort": "low"}, {"effort": "future", "description": "New"}],
                 "default_reasoning_level": "future", "input_modalities": ["text", "image", "audio", "new"],
                 "service_tiers": [{"id": "priority", "name": "Fast"}],
                 "context_window": 12345, "base_instructions": "instructions".repeat(90_000)},
                {"visibility": "other", "slug": "private"},
                {"visibility": "list", "slug": "apple", "display_name": "Apple", "supported_reasoning_levels": []}
            ]});
            Response::new(Full::new(Bytes::from(reply.to_string())))
        })
        .await;
        let catalog = request(&server).await.unwrap();
        let [first, second] = catalog.offered.as_slice() else { panic!("expected two offers") };
        assert_eq!(catalog.initial(), Some(first));
        assert_eq!(first.model.as_str(), "plum");
        assert_eq!(first.label, "Plum");
        assert_eq!(first.description.as_deref(), Some("First"));
        assert_eq!(first.inputs, [Input::Images, Input::Audio]);
        assert_eq!(first.context_tokens, Some(12345));
        assert_eq!(first.speeds[0].id(), Some("priority"));
        assert_eq!(first.speed_info.as_ref().unwrap().labels[0].name, "Fast");
        assert!(second.speeds.is_empty());
        assert_eq!(first.efforts[0].id(), &Effort::Low);
        assert_eq!(first.efforts[1].id().as_str(), Some("future"));
        assert_eq!(first.default_effort, Effort::parse("future"));
        assert_eq!(second.model.as_str(), "apple");
        assert!(second.efforts.is_empty());
        assert!(!serde_json::to_string(&catalog).unwrap().contains("instructions"));
    }

    #[tokio::test]
    async fn names_alone_or_an_impossible_effort_cannot_replace_a_good_catalog() {
        let model = json!({"visibility":"list","slug":"plum","display_name":"Plum"});
        for levels in [json!(null), json!([{"effort":"with space"}]), json!([{"effort":"low"}])] {
            let mut entry = model.clone();
            if !levels.is_null() {
                entry["supported_reasoning_levels"] = levels;
                entry["default_reasoning_level"] = json!("high");
            }
            let reply = json!({"models":[entry]}).to_string();
            let server = StandIn::answering(move |_| Response::new(Full::new(Bytes::from(reply.clone())))).await;
            assert!(matches!(request(&server).await, Err(ModelError::Incomplete)));
        }
    }

    #[tokio::test]
    async fn a_redirect_cannot_take_the_token_and_errors_never_repeat_the_body() {
        for status in [302, 401, 503] {
            let server = StandIn::answering(move |_| {
                Response::builder()
                    .status(status)
                    .header("location", "/elsewhere")
                    .body(Full::new(Bytes::from_static(b"plan-access")))
                    .unwrap()
            })
            .await;
            let error = request(&server).await.unwrap_err();
            if status == 401 {
                assert!(matches!(error, ModelError::AccessRefused));
            } else {
                assert!(error.to_string().contains(&status.to_string()));
            }
            assert!(!error.to_string().contains("plan-access"));
            assert_eq!(server.heard().len(), 1);
        }
    }

    #[tokio::test]
    async fn even_a_catalog_with_instructions_has_a_size_limit() {
        let server = StandIn::answering(|_| {
            let mut body = br#"{"models":[]}"#.to_vec();
            body.resize(LONGEST_CATALOG + 1, b' ');
            Response::new(Full::new(Bytes::from(body)))
        })
        .await;
        assert!(matches!(
            request(&server).await,
            Err(ModelError::Request(Failure::Unreadable { what: "too much data", .. }))
        ));
    }
}
