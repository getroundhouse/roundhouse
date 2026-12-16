use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use protocol::model::{AgentDescription, AgentKind, AgentSessionId, ModelName};
use protocol::worker::AgentSpec;
use serde_json::json;
use tokio::sync::mpsc;

use crate::conformance::capture::Tap;
use crate::conformance::http::Server;
use crate::conformance::json_rpc::{self, JsonRpcAgent};
use crate::conformance::scenario::{Against, Failed, Scenario};
use crate::conformance::trial::{Live, Report};
use crate::conformance::{quoted, replay as replayer};
use crate::jsonrpc::Dialect;
use crate::{AgentError, AgentOptions, AgentOutput, AgentProcess};

struct Codex;

pub(crate) async fn live(scenario: &'static Scenario, against: Against, options: &AgentOptions) -> Live {
    json_rpc::live(&Codex, scenario, against, options).await
}

pub async fn replay(scenario: &'static Scenario, fixture: &str) -> Report {
    replayer::replay(&Codex, scenario, fixture).await
}

#[async_trait]
impl JsonRpcAgent for Codex {
    fn name(&self) -> &'static str {
        "Codex"
    }

    fn dialect(&self) -> Dialect {
        Dialect::Bare
    }

    fn description(&self) -> AgentDescription {
        crate::codex::description()
    }

    fn model(&self) -> ModelName {
        ModelName::named("gpt-6-luna")
    }

    async fn start(
        &self,
        bin: PathBuf,
        spec: AgentSpec,
        output: mpsc::Sender<AgentOutput>,
        options: AgentOptions,
        tap: Option<Tap>,
    ) -> Result<Arc<dyn AgentProcess>, AgentError> {
        match tap {
            Some(tap) => crate::codex::spawn_tapped(bin, spec, output, options, tap).await,
            None => crate::codex::spawn_at(bin, spec, output, options).await,
        }
    }

    async fn scripted_model(&self, scenario: &'static Scenario) -> std::io::Result<Server> {
        super::responses::start(scenario).await
    }

    fn prepare(
        &self,
        room: &Path,
        options: &AgentOptions,
        model: Option<&Server>,
    ) -> std::io::Result<(PathBuf, Vec<(String, String)>)> {
        let cli = crate::binary::resolve_binary("codex", &[], &options.binary)
            .ok_or_else(|| std::io::Error::other("codex CLI not found"))?;
        let Some(model) = model else { return Ok((cli, Vec::new())) };
        sandboxed(room, &cli, options.binary.home.as_deref(), model)
    }

    fn named(&self, room: &Path) -> Vec<(String, String)> {
        let mut named = vec![(room.display().to_string(), "/scratch".into())];
        if let Ok(resolved) = room.canonicalize() {
            named.push((resolved.display().to_string(), "/scratch".into()));
        }
        named
    }

    /// Deletes only the conversation this trial created. No history of the person's is listed.
    async fn forget(&self, bin: &Path, options: &AgentOptions, work: &Path, id: &AgentSessionId) -> Result<(), Failed> {
        let (output, mut receiver) = mpsc::channel(64);
        let reader = tokio::spawn(async move { while receiver.recv().await.is_some() {} });
        let process = super::super::running::transport(
            bin,
            work,
            &[],
            crate::registry::on(AgentKind::Codex, super::super::one_off::ONE_OFF_MODEL)
                .map_err(|e| Failed(e.to_string()))?,
            output,
            options,
            None,
        )
        .await
        .map_err(|e| Failed(e.to_string()))?;
        let result = process.shared.rpc.ask("thread/delete", json!({"threadId":id})).await;
        process.stop().await;
        drop(process);
        let _ = reader.await;
        result.map(drop).map_err(|e| Failed(format!("removing the trial's native conversation: {e}")))
    }
}

/// Codex in macOS's sandbox, able to reach only `model` and not this machine's home, and the environment it's launched
/// with.
fn sandboxed(
    room: &Path,
    cli: &Path,
    machine_home: Option<&Path>,
    model: &Server,
) -> std::io::Result<(PathBuf, Vec<(String, String)>)> {
    let home = room.join("home");
    std::fs::create_dir_all(home.join(".codex"))?;
    let settings = json!({"model_provider":"scripted","features.code_mode_host":true,"features.shell_snapshot":false,
        "features.apps":false,"analytics.enabled":false,"model_providers.scripted.name":"Scripted",
        "model_providers.scripted.base_url":format!("{}/v1",model.url()),"model_providers.scripted.wire_api":"responses",
        "model_providers.scripted.requires_openai_auth":false,"model_providers.scripted.supports_websockets":false,
        "model_providers.scripted.request_max_retries":0,"model_providers.scripted.stream_max_retries":0});
    let mut args = String::new();
    for (key, value) in settings.as_object().into_iter().flatten() {
        let _ = write!(args, " -c {}", quoted(Path::new(&format!("{key}={value}"))));
    }
    let cli = cli.canonicalize()?;
    let install = cli
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| std::io::Error::other("Codex has no installation directory"))?;
    let bin = crate::conformance::sandboxed(room, &cli, machine_home, model.port(), Some(install), &args)?;
    Ok((
        bin,
        vec![
            ("HOME".into(), home.display().to_string()),
            ("CODEX_HOME".into(), home.join(".codex").display().to_string()),
            ("HTTPS_PROXY".into(), "http://127.0.0.1:9".into()),
            ("HTTP_PROXY".into(), "http://127.0.0.1:9".into()),
            ("NO_PROXY".into(), "127.0.0.1,localhost".into()),
        ],
    ))
}
