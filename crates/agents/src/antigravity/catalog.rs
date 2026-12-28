use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::capability::settings::{Effort, EffortOffer, Input, ModelCatalog, ModelOffer, Stage};
use protocol::model::{AgentSessionId, ModelName};
use serde_json::json;
use tokio::sync::mpsc;

use super::description::TITLE_MODEL;
use super::files::{ConversationFiles, effective_home};
use super::probe::Probe;
use super::{claims, launch, one_off, running};
use crate::{AgentError, AgentOptions, AgentPreflight, acp};

const CLOSE_WAIT: Duration = Duration::from_secs(3);

pub async fn preflight(options: &AgentOptions, cwd: &Path) -> Result<AgentPreflight, AgentError> {
    match preflight_until(options, cwd, std::future::pending::<std::convert::Infallible>()).await {
        Ok(result) => result,
        Err(never) => match never {},
    }
}

/// Like [`preflight`], stopping early when `stop` resolves, awaiting full CLI process exit, and removing the scratch
/// conversation files before returning.
pub async fn preflight_until<T>(
    options: &AgentOptions,
    cwd: &Path,
    stop: impl std::future::Future<Output = T>,
) -> Result<Result<AgentPreflight, AgentError>, T> {
    if options.login.is_some() {
        return Ok(Err(AgentError::Refused("Antigravity uses the login on its worker's machine".into())));
    }
    let mut stop = std::pin::pin!(stop);
    let mut probe = Probe::default();
    let mut env = Vec::new();
    let account = tokio::select! {
        biased;
        stopped = &mut stop => {
            probe.reap().await;
            return Err(stopped);
        },
        checked = one_off::account_with_probe(&mut probe, options, cwd, &mut env) => match checked {
            Ok(account) => account,
            Err(error) => return Ok(Err(error)),
        },
    };
    if !account.logged_in {
        return Ok(Ok(AgentPreflight::NotLoggedIn));
    }
    match query_catalog_until(options, cwd, env, &mut stop).await {
        Ok(Ok(catalog)) => Ok(Ok(AgentPreflight::Ready { catalog, account: Some(account) })),
        Ok(Err(error)) => Ok(Err(error)),
        Err(stopped) => Err(stopped),
    }
}

async fn query_catalog_until<T>(
    options: &AgentOptions,
    cwd: &Path,
    env: Vec<(String, String)>,
    stop: &mut std::pin::Pin<&mut impl std::future::Future<Output = T>>,
) -> Result<Result<ModelCatalog, AgentError>, T> {
    let mut probe = Probe::default();
    let process = tokio::select! {
        biased;
        stopped = &mut *stop => {
            probe.reap().await;
            return Err(stopped);
        },
        opened = open_uninitialized(&mut probe, options, cwd, env) => match opened {
            Ok(process) => process,
            Err(error) => return Ok(Err(error)),
        },
    };
    let opened_session = Arc::new(Mutex::new(None::<AgentSessionId>));
    let query = async {
        launch::initialize(&process.shared).await?;
        read(&process.shared, cwd, &opened_session).await
    };
    let outcome = tokio::select! {
        biased;
        stopped = &mut *stop => Err(stopped),
        result = query => Ok(result),
    };
    let session_id = opened_session.lock().take();
    if outcome.is_ok()
        && let Some(id) = &session_id
    {
        let _ = tokio::time::timeout(CLOSE_WAIT, process.shared.rpc().ask("session/close", json!({ "sessionId": id })))
            .await;
    }
    process.shared.run.stop().await;
    if let Some(id) = &session_id
        && let Some(home) = effective_home(&[], options)
        && let Some(files) = ConversationFiles::of(home, id)
    {
        files.remove().await;
    }
    outcome
}

async fn open_uninitialized(
    probe: &mut Probe,
    options: &AgentOptions,
    cwd: &Path,
    env: Vec<(String, String)>,
) -> Result<Arc<running::AntigravityProcess>, AgentError> {
    let local_options = AgentOptions { tools: None, ..options.clone() };
    let bin = running::binary(&local_options)?;
    let (tx, rx) = mpsc::channel(1);
    drop(rx);
    let context = running::LaunchContext {
        bin,
        cwd: cwd.to_path_buf(),
        env,
        options: local_options,
        purpose: launch::Purpose::Preflight,
        primary: None,
    };
    let initial = (ModelName::named(TITLE_MODEL), claims::plan(), Effort::Unset, false);
    running::open_process(probe, context, initial, tx, None).await
}

async fn read(
    shared: &running::Shared,
    cwd: &Path,
    opened_session: &Mutex<Option<AgentSessionId>>,
) -> Result<ModelCatalog, AgentError> {
    let rpc = shared.rpc();
    let created = rpc.ask("session/new", json!({ "cwd": cwd, "mcpServers": [] })).await?;
    let parsed = acp::parse_session_response(&created)
        .ok_or_else(|| AgentError::Failed("Antigravity returned no session ID".into()))?;
    let session_id = AgentSessionId::from(parsed.session_id);
    *opened_session.lock() = Some(session_id.clone());

    let model_opt = parsed
        .config_options
        .iter()
        .find(|opt| opt.id == "model")
        .ok_or_else(|| AgentError::Failed("Antigravity returned no model options".into()))?;
    let active_model = model_opt.current_value.as_deref().filter(|v| !v.is_empty());
    let available = parsed.models.as_ref().map_or(&[][..], |models| models.available_models.as_slice());

    let mut offered = Vec::with_capacity(model_opt.options.len());
    for choice in &model_opt.options {
        let Ok(model) = ModelName::try_from(choice.value.clone()) else {
            continue;
        };
        let is_active = active_model == Some(choice.value.as_str());
        let thought_level = if is_active {
            find_thought_level(&parsed.config_options).cloned()
        } else {
            let reply = rpc
                .ask(
                    "session/set_config_option",
                    json!({ "sessionId": session_id, "configId": "model", "value": choice.value }),
                )
                .await?;
            parse_config_options(&reply).and_then(|opts| find_thought_level(&opts).cloned())
        };
        let efforts = thought_level.as_ref().map_or_else(Vec::new, parse_effort_offers);
        let default_effort =
            thought_level.as_ref().and_then(|tl| default_effort_for(&choice.value, is_active, tl, &efforts, available));
        let label = if choice.name.is_empty() { choice.value.clone() } else { choice.name.clone() };
        offered.push(ModelOffer {
            model,
            label,
            description: choice.description.clone().filter(|d| !d.is_empty()),
            model_provider: None,
            efforts,
            default_effort,
            resolved_model: None,
            speed_info: None,
            speeds: Vec::new(),
            inputs: vec![Input::Images],
            context_tokens: None,
            price: None,
            stage: Stage::Current,
            credit_plans: Vec::new(),
        });
    }

    let default_model = active_model
        .and_then(|name| ModelName::try_from(name.to_owned()).ok())
        .filter(|id| offered.iter().any(|offer| offer.model == *id))
        .or_else(|| offered.first().map(|offer| offer.model.clone()));
    Ok(ModelCatalog { offered, default_model })
}

fn parse_config_options(reply: &serde_json::Value) -> Option<Vec<acp::ConfigOption>> {
    reply.get("configOptions").and_then(|v| serde_json::from_value::<Vec<acp::ConfigOption>>(v.clone()).ok())
}

fn find_thought_level(options: &[acp::ConfigOption]) -> Option<&acp::ConfigOption> {
    options.iter().find(|opt| opt.id == "thought_level")
}

pub(super) fn parse_effort_offers(thought_level: &acp::ConfigOption) -> Vec<EffortOffer> {
    thought_level
        .options
        .iter()
        .filter_map(|choice| {
            let id = Effort::parse(&choice.value)?;
            Some(if matches!(id, Effort::Named(_)) && !choice.name.is_empty() {
                EffortOffer::Named { id, label: choice.name.clone() }
            } else {
                EffortOffer::Id(id)
            })
        })
        .collect()
}

pub(super) fn default_effort_for(
    model_id: &str,
    is_active: bool,
    thought_level: &acp::ConfigOption,
    efforts: &[EffortOffer],
    available: &[acp::AvailableModel],
) -> Option<Effort> {
    if efforts.is_empty() {
        return None;
    }
    let offered = |effort: &Effort| efforts.iter().any(|item| item.id() == effort);
    let current = thought_level.current_value.as_deref().and_then(Effort::parse).filter(offered);
    if is_active && let Some(effort) = current {
        return Some(effort);
    }
    // `agy`'s `availableModels` lists each Gemini model's default effort first; Claude entries are ordered
    // `low`, `medium`, `high`, while `agy` defaults Claude to `medium`.
    if !model_id.starts_with("claude-") {
        let prefix = format!("{model_id}-");
        if let Some(first) = available.iter().find_map(|entry| {
            entry.model_id.strip_prefix(&prefix).and_then(Effort::parse).filter(|effort| offered(effort))
        }) {
            return Some(first);
        }
    } else if offered(&Effort::Medium) {
        return Some(Effort::Medium);
    }
    current.or_else(|| efforts.first().map(|item| item.id().clone()))
}
