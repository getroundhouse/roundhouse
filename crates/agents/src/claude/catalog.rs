//! Discovers Claude Code's offered models and effort levels from its `initialize` control reply.
//! See `docs/reference/claude-cli.md#listing-models-before-a-prompt`.

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use process::GroupGuard;
use protocol::capability::settings::{Effort, EffortOffer, Input, ModelCatalog, ModelOffer, Stage};
use protocol::model::ModelName;
use serde::Deserialize;
use serde_json::Value;
use tokio::io::AsyncReadExt as _;

use super::account;
use super::login_check::{self, Output};
use super::process::{resolve_binary, start};
use crate::starting::{Launched, stop_and_reap};
use crate::{AgentError, AgentOptions, AgentPreflight};

/// Avoids `--bare`, which disables OAuth and keychain reads, while still blocking user MCP servers, hooks, slash
/// commands, and session files.
const PREFLIGHT_ARGS: &[&str] = &[
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--permission-prompt-tool",
    "stdio",
    "--strict-mcp-config",
    "--setting-sources",
    "",
    "--no-session-persistence",
    "--disable-slash-commands",
];

const EOF_GRACE: Duration = Duration::from_millis(500);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawModel {
    value: String,
    #[serde(default)]
    resolved_model: Option<String>,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    overflow: bool,
    #[serde(default)]
    supports_effort: Option<bool>,
    #[serde(default)]
    supported_effort_levels: Vec<String>,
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
    let account = if options.login.is_none() {
        let account = match account::account_until(options, cwd, &mut stop).await {
            Ok(Ok(account)) => account,
            Ok(Err(error)) => return Ok(Err(error)),
            Err(stopped) => return Err(stopped),
        };
        if !account.logged_in {
            return Ok(Ok(AgentPreflight::NotLoggedIn));
        }
        Some(account)
    } else {
        None
    };
    match query_catalog_until(options, cwd, &mut stop).await {
        Ok(Ok(catalog)) => Ok(Ok(AgentPreflight::Ready { catalog, account })),
        Ok(Err(error)) => Ok(Err(error)),
        Err(stopped) => Err(stopped),
    }
}

async fn query_catalog_until<T>(
    options: &AgentOptions,
    cwd: &Path,
    stop: &mut std::pin::Pin<&mut impl std::future::Future<Output = T>>,
) -> Result<Result<ModelCatalog, AgentError>, T> {
    let launched = tokio::select! {
        biased;
        stopped = &mut *stop => return Err(stopped),
        started = async { open(options, cwd) } => match started {
            Ok(launched) => launched,
            Err(error) => return Ok(Err(error)),
        },
    };
    let Launched { mut child, record, mut stdin, stdout, mut stderr } = launched;
    let pid = record.pid;
    let running = GroupGuard::new(pid, options.pid_file.clone());
    let stderr_task = tokio::spawn(async move {
        let mut bytes = Vec::new();
        let _ = stderr.read_to_end(&mut bytes).await;
        bytes
    });
    let mut output = Output::new(stdout);
    let query = login_check::initialize_and_read(&mut stdin, &mut output, options.login.as_ref(), false);
    let outcome = tokio::select! {
        biased;
        stopped = &mut *stop => Err(stopped),
        reply = query => Ok(reply.and_then(|value| parse_catalog(&value))),
    };
    drop(stdin);
    let grace = matches!(outcome, Ok(Ok(_))).then_some(EOF_GRACE);
    stop_and_reap(&mut child, pid, grace).await;
    running.finished();
    let stderr_bytes = stderr_task.await.unwrap_or_default();
    match outcome {
        Err(stopped) => Err(stopped),
        Ok(Ok(catalog)) => Ok(Ok(catalog)),
        Ok(Err(error)) => Ok(Err(with_stderr(error, &stderr_bytes))),
    }
}

fn open(options: &AgentOptions, cwd: &Path) -> Result<Launched, AgentError> {
    let bin = resolve_binary(&options.binary).ok_or(AgentError::NotInstalled)?;
    let mut command = crate::starting::piped(&bin, cwd);
    command.args(PREFLIGHT_ARGS);
    let child = start(&mut command, &bin, cwd, options.login.as_ref(), &options.environment)?;
    Launched::new("Claude", &bin, child, options.pid_file.as_deref())
}

fn with_stderr(error: AgentError, stderr: &[u8]) -> AgentError {
    if !matches!(error, AgentError::Refused(_)) {
        return error;
    }
    let detail = String::from_utf8_lossy(stderr).trim().to_string();
    if detail.is_empty() { error } else { AgentError::Failed(format!("{error}: {detail}")) }
}

pub(super) fn parse_catalog(reply: &Value) -> Result<ModelCatalog, AgentError> {
    let raw_models =
        reply.get("models").ok_or_else(|| AgentError::Failed("Claude Code returned no model list".into()))?;
    let entries: Vec<RawModel> = serde_json::from_value(raw_models.clone())
        .map_err(|error| AgentError::Failed(format!("Claude Code returned an unreadable model list: {error}")))?;
    let default_resolved = entries
        .iter()
        .find(|entry| entry.value == "default")
        .and_then(|entry| entry.resolved_model.as_deref())
        .filter(|resolved| !resolved.is_empty())
        .map(str::to_owned);

    let mut offered = Vec::new();
    let mut seen = HashSet::new();
    let mut default_model = None;
    for entry in entries {
        if entry.overflow || entry.value == "default" {
            continue;
        }
        let Ok(model) = ModelName::try_from(entry.value.clone()) else {
            continue;
        };
        if !seen.insert(model.clone()) {
            continue;
        }
        if default_model.is_none()
            && let Some(resolved) = default_resolved.as_deref()
            && (entry.resolved_model.as_deref() == Some(resolved) || entry.value == resolved)
        {
            default_model = Some(model.clone());
        }
        offered.push(to_offer(model, entry));
    }
    let default_model = default_model.or_else(|| offered.first().map(|offer| offer.model.clone()));
    Ok(ModelCatalog { offered, default_model })
}

fn to_offer(model: ModelName, entry: RawModel) -> ModelOffer {
    let efforts: Vec<EffortOffer> = if entry.supports_effort == Some(false) {
        Vec::new()
    } else {
        entry.supported_effort_levels.iter().filter_map(|raw| Effort::parse(raw)).map(EffortOffer::Id).collect()
    };
    let default_effort = default_effort_for(&efforts);
    let label = if entry.display_name.is_empty() { entry.value } else { entry.display_name };
    let resolved_model = entry.resolved_model.and_then(|raw| ModelName::try_from(raw).ok()).filter(|id| id != &model);
    let credit_plans = credit_plans(resolved_model.as_ref().unwrap_or(&model));
    ModelOffer {
        model,
        label,
        description: entry.description.filter(|d| !d.is_empty()),
        model_provider: None,
        efforts,
        default_effort,
        resolved_model,
        speed_info: None,
        speeds: Vec::new(),
        inputs: vec![Input::Images],
        context_tokens: None,
        price: None,
        stage: Stage::Current,
        credit_plans,
    }
}

/// The CLI lists Fable for every plan. A standard Team seat needs credits for it too, but the CLI names its plan as it
/// does a premium seat's, which includes Fable.
fn credit_plans(version: &ModelName) -> Vec<String> {
    if version.family_label().starts_with("Fable") { vec!["Pro".into()] } else { Vec::new() }
}

fn default_effort_for(efforts: &[EffortOffer]) -> Option<Effort> {
    if efforts.is_empty() {
        return None;
    }
    for preferred in [Effort::Xhigh, Effort::High] {
        if efforts.iter().any(|offer| offer.id() == &preferred) {
            return Some(preferred);
        }
    }
    efforts.first().map(|offer| offer.id().clone())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn drops_overflow_and_default_rows_while_resolving_defaults_and_efforts() {
        let reply = json!({
            "models": [
                {
                    "value": "default",
                    "resolvedModel": "claude-opus-5-5",
                    "displayName": "Default (recommended)",
                    "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]
                },
                {
                    "value": "fable",
                    "resolvedModel": "claude-fable-5-2",
                    "displayName": "Fable 5.2",
                    "description": "For your toughest challenges",
                    "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]
                },
                {
                    "value": "opus",
                    "resolvedModel": "claude-opus-5-5",
                    "displayName": "Opus 5.5",
                    "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]
                },
                {
                    "value": "claude-opus-4-6",
                    "resolvedModel": "claude-opus-4-6",
                    "displayName": "Opus 4.6",
                    "overflow": true,
                    "supportedEffortLevels": ["low", "medium", "high", "max"]
                },
                {
                    "value": "us.anthropic.claude-opus-4-1-20250805-v1:0",
                    "resolvedModel": "us.anthropic.claude-opus-4-1-20250805-v1:0",
                    "displayName": "Opus 4.1",
                    "supportsEffort": false,
                    "supportedEffortLevels": ["low", "high"]
                }
            ]
        });

        let catalog = parse_catalog(&reply).unwrap();
        let ids: Vec<&str> = catalog.offered.iter().map(|o| o.model.as_str()).collect();
        assert_eq!(ids, ["fable", "opus", "us.anthropic.claude-opus-4-1-20250805-v1:0"]);
        assert_eq!(catalog.default_model, Some(ModelName::named("opus")));
        assert_eq!(catalog.offered[0].label, "Fable 5.2");
        let pin = ModelName::named("claude-opus-5-5");
        assert_eq!(catalog.offered[1].resolved_model.as_ref(), Some(&pin));
        assert_eq!(catalog.offer(&pin), Some(&catalog.offered[1]));
        assert_eq!(catalog.offered[0].default_effort, Some(Effort::Xhigh));
        assert!(catalog.offered[2].efforts.is_empty());
        assert_eq!(catalog.offered[2].default_effort, None);
    }

    #[test]
    fn falls_back_from_xhigh_to_high_when_a_model_omits_xhigh() {
        let reply = json!({
            "models": [
                {
                    "value": "us.anthropic.claude-sonnet-4-6[1m]",
                    "resolvedModel": "us.anthropic.claude-sonnet-4-6[1m]",
                    "displayName": "Sonnet 4.6 (1M context)",
                    "supportedEffortLevels": ["low", "medium", "high", "max"]
                }
            ]
        });
        let catalog = parse_catalog(&reply).unwrap();
        assert_eq!(catalog.default_model, Some(ModelName::named("us.anthropic.claude-sonnet-4-6[1m]")));
        assert_eq!(catalog.offered[0].default_effort, Some(Effort::High));
    }

    #[test]
    fn refuses_a_reply_with_no_models_field() {
        assert!(parse_catalog(&json!({"account": {}})).is_err());
    }
}
