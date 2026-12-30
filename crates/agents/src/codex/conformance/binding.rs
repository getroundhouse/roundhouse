use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use protocol::model::{AgentConversationId, AgentDescription, AgentKind, ModelName};
use protocol::worker::AgentSpec;
use serde_json::json;
use tokio::sync::mpsc;

use crate::conformance::capture::Tap;
use crate::conformance::http::Server;
use crate::conformance::json_rpc::{self, JsonRpcAgent};
use crate::conformance::scenario::{Against, Failed, Scenario};
use crate::conformance::trial::Live;
use crate::jsonrpc::Dialect;
use crate::{AgentError, AgentOptions, AgentOutput, AgentProcess};

struct Codex;

pub(crate) async fn live(scenario: &'static Scenario, against: Against, options: &AgentOptions) -> Live {
    json_rpc::live(&Codex, scenario, against, options).await
}

#[cfg(unix)]
pub async fn replay(scenario: &'static Scenario, fixture: &str) -> crate::conformance::trial::Report {
    crate::conformance::replay::replay(&Codex, scenario, fixture).await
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
        let home = room.join("home");
        let config = home.join(".codex");
        std::fs::create_dir_all(&config)?;
        let settings = format!(
            r#"model_provider = "scripted"
features.code_mode_host = true
features.shell_snapshot = false
features.apps = false
analytics.enabled = false

[model_providers.scripted]
name = "Scripted"
base_url = "{}/v1"
wire_api = "responses"
requires_openai_auth = false
supports_websockets = false
request_max_retries = 0
stream_max_retries = 0
"#,
            model.url()
        );
        std::fs::write(config.join("config.toml"), settings)?;
        let mut env = crate::conformance::scratch_home(&home);
        env.push(("CODEX_HOME".into(), config.display().to_string()));
        Ok((cli, env))
    }

    fn named(&self, room: &Path) -> Vec<(String, String)> {
        // The resolved path first, since on macOS it holds the other.
        let resolved = room.canonicalize().unwrap_or_else(|_| room.to_path_buf());
        [resolved, room.to_path_buf()].map(|path| (path.display().to_string(), "/scratch".into())).into()
    }

    /// Deletes only the conversation this trial created. No history of the person's is listed.
    async fn forget(
        &self,
        bin: &Path,
        options: &AgentOptions,
        work: &Path,
        id: &AgentConversationId,
    ) -> Result<(), Failed> {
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
            false,
            false,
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
