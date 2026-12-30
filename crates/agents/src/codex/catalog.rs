use std::collections::HashSet;
use std::path::Path;

use protocol::capability::settings::{Effort, EffortOffer, Input, ModelCatalog, ModelOffer, ServiceTier, Stage};
use protocol::model::ModelName;
use serde::Deserialize;
use serde_json::json;

use crate::{AgentError, AgentOptions, AgentPreflight};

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
            credit_plans: Vec::new(),
        }
        .with_codex_tiers(self.service_tiers)
    }
}

pub async fn preflight(options: &AgentOptions, cwd: &Path) -> Result<AgentPreflight, AgentError> {
    match preflight_until(options, cwd, std::future::pending::<std::convert::Infallible>()).await {
        Ok(result) => result,
        Err(never) => match never {},
    }
}

/// Like [`preflight`], stopping early when `stop` resolves and awaiting full CLI process exit before returning.
pub async fn preflight_until<T>(
    options: &AgentOptions,
    cwd: &Path,
    stop: impl std::future::Future<Output = T>,
) -> Result<Result<AgentPreflight, AgentError>, T> {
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
        super::launch::initialize(&process.shared, false).await?;
        let account = if options.login.is_none() {
            let account = super::one_off::read_account(&process.shared.rpc).await?;
            if !account.logged_in {
                return Ok(AgentPreflight::NotLoggedIn);
            }
            Some(account)
        } else {
            None
        };
        let catalog = read(&process.shared.rpc).await?;
        Ok(AgentPreflight::Ready { catalog, account })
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

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::path::{Path, PathBuf};

    use protocol::model::{AgentAccount, AgentLogin, LoginToken, ModelName};

    use super::*;
    use crate::BinaryLookup;

    fn write_script(dir: &Path, body: &str) -> PathBuf {
        let script = dir.join("fake-codex");
        process::testing::write_program(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
        script
    }

    fn options(script: PathBuf, login: Option<AgentLogin>) -> AgentOptions {
        AgentOptions {
            binary: BinaryLookup { explicit: Some(script), path: None, home: None },
            login,
            ..AgentOptions::default()
        }
    }

    #[tokio::test]
    async fn ambient_preflight_returns_account_and_models_or_short_circuits_when_signed_out() {
        let dir = tempfile::tempdir().unwrap();
        let signed_in = write_script(
            dir.path(),
            r#"while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"id":1,"result":{"userAgent":"codex/0.1"}}\n' ;;
    *'"method":"account/read"'*)
      printf '{"id":2,"result":{"account":{"type":"chatgpt","email":"dev@example.com","planType":"pro"},"requiresOpenaiAuth":true}}\n' ;;
    *'"method":"model/list"'*)
      printf '{"id":3,"result":{"data":[{"model":"gpt-5.4","displayName":"GPT-5.4","supportedReasoningEfforts":[{"reasoningEffort":"high"}],"defaultReasoningEffort":"high","isDefault":true,"hidden":false}],"nextCursor":null}}\n' ;;
  esac
done"#,
        );
        let ready = preflight(&options(signed_in, None), dir.path()).await.unwrap();
        let AgentPreflight::Ready { catalog, account } = ready else { panic!("expected Ready, got {ready:?}") };
        assert_eq!(catalog.default_model, Some(ModelName::named("gpt-5.4")));
        assert_eq!(
            account,
            Some(AgentAccount {
                id: Some("codex:dev@example.com".into()),
                logged_in: true,
                model_provider: Some("OpenAI".into()),
                plan: Some("pro".into()),
                login: Some("chatgpt".into()),
                email: Some("dev@example.com".into()),
            })
        );

        let models_called = dir.path().join("models-called");
        let signed_out = dir.path().join("fake-codex-out");
        process::testing::write_program(
            &signed_out,
            format!(
                r#"#!/bin/sh
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '{{"id":1,"result":{{"userAgent":"codex/0.1"}}}}\n' ;;
    *'"method":"account/read"'*)
      printf '{{"id":2,"result":{{"account":null,"requiresOpenaiAuth":true}}}}\n' ;;
    *'"method":"model/list"'*)
      touch '{}' ;;
  esac
done"#,
                models_called.display()
            ),
        )
        .unwrap();
        assert_eq!(preflight(&options(signed_out, None), dir.path()).await.unwrap(), AgentPreflight::NotLoggedIn);
        assert!(!models_called.exists(), "signed-out ambient preflight should not call model/list");
    }

    #[tokio::test]
    async fn custom_provider_without_openai_auth_and_hub_logins_still_discover_models() {
        let dir = tempfile::tempdir().unwrap();
        let custom = write_script(
            dir.path(),
            r#"while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"id":1,"result":{"userAgent":"codex/0.1"}}\n' ;;
    *'"method":"account/read"'*)
      printf '{"id":2,"result":{"account":null,"requiresOpenaiAuth":false}}\n' ;;
    *'"method":"model/list"'*)
      printf '{"id":3,"result":{"data":[{"model":"local-llm","displayName":"Local","supportedReasoningEfforts":[],"isDefault":true,"hidden":false}],"nextCursor":null}}\n' ;;
  esac
done"#,
        );
        let ready = preflight(&options(custom, None), dir.path()).await.unwrap();
        let AgentPreflight::Ready { catalog, account } = ready else { panic!("expected Ready, got {ready:?}") };
        assert_eq!(catalog.default_model, Some(ModelName::named("local-llm")));
        assert_eq!(account, Some(AgentAccount { logged_in: true, ..Default::default() }));

        let account_called = dir.path().join("account-called");
        let hub_login = dir.path().join("fake-codex-hub");
        process::testing::write_program(
            &hub_login,
            format!(
                r#"#!/bin/sh
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '{{"id":1,"result":{{"userAgent":"codex/0.1"}}}}\n' ;;
    *'"method":"account/read"'*)
      touch '{}' ;;
    *'"method":"model/list"'*)
      printf '{{"id":2,"result":{{"data":[{{"model":"gpt-5","displayName":"GPT-5","supportedReasoningEfforts":[],"isDefault":true,"hidden":false}}],"nextCursor":null}}}}\n' ;;
  esac
done"#,
                account_called.display()
            ),
        )
        .unwrap();
        let login = Some(AgentLogin { token: LoginToken::new("hub-token") });
        let ready = preflight(&options(hub_login, login), dir.path()).await.unwrap();
        assert!(matches!(ready, AgentPreflight::Ready { account: None, .. }));
        assert!(!account_called.exists(), "hub-held login skips ambient account/read");
    }
}
