use async_trait::async_trait;
use protocol::capability::settings::ModelCatalog;
use protocol::client::{ApiError, ErrorCode, Outcome};
use protocol::model::{AgentKind, AgentLogin, RepoOrigin};
use protocol::preflight::{Asked, Question};
use protocol::provider::OpenPreflight;
use providers::Provider;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use super::lookup::PREFLIGHT_TIMEOUT;
use crate::child_process::{self, Stderr};
use crate::error::provider_failed;
use crate::machine_environment::MachineEnvironment;

/// Asks an agent, as `provider` runs it, which models it offers.
#[async_trait]
pub trait ModelPreflight: Send + Sync {
    async fn models(
        &self,
        provider: &dyn Provider,
        project: RepoOrigin,
        agent: AgentKind,
        login: Option<AgentLogin>,
        cli_source: protocol::model::CliSource,
    ) -> Result<ModelCatalog, ApiError>;
}

/// Runs the command `provider` gives for it, as everything the hub starts runs.
pub(crate) struct PreflightProgram {
    machine: MachineEnvironment,
}

impl PreflightProgram {
    pub(crate) fn new(machine: MachineEnvironment) -> Self {
        Self { machine }
    }
}

#[async_trait]
impl ModelPreflight for PreflightProgram {
    async fn models(
        &self,
        provider: &dyn Provider,
        project: RepoOrigin,
        agent: AgentKind,
        login: Option<AgentLogin>,
        cli_source: protocol::model::CliSource,
    ) -> Result<ModelCatalog, ApiError> {
        let command =
            provider.open_preflight(&OpenPreflight { project, agent }).await.map_err(|e| provider_failed(&e))?;
        let (program, args) = (&command.program, &command.args);
        let mut child = child_process::spawn(program, args, &command.env, &self.machine, Stderr::Hubs)
            .map_err(|e| failed(e.to_string()))?;
        let exchange = async {
            let asked =
                Asked { version: protocol::preflight::VERSION, question: Question::Models { login, cli_source } };
            let frame = protocol::frame::encode(&asked).map_err(|e| failed(e.to_string()))?;
            child.writer.write_all(&frame).await.map_err(|e| failed(e.to_string()))?;
            let mut reply = Vec::new();
            BufReader::new(child.reader)
                .take(protocol::frame::MAX_FRAME_BYTES as u64 + 1)
                .read_until(b'\n', &mut reply)
                .await
                .map_err(|e| failed(e.to_string()))?;
            if reply.len() > protocol::frame::MAX_FRAME_BYTES {
                return Err(failed("preflight answer is too large"));
            }
            if reply.is_empty() {
                return Err(failed("preflight ended without an answer"));
            }
            match protocol::frame::decode(&reply).map_err(|e| failed(e.to_string()))? {
                Outcome::Response(catalog) => Ok(catalog),
                Outcome::Error(error) => Err(error),
            }
        };
        let result = tokio::time::timeout(PREFLIGHT_TIMEOUT, exchange).await;
        drop(child.writer);
        child.process.end(crate::worker_link::STOP_GRACE).await;
        result.map_err(|_| failed("timed out waiting for model preflight"))?
    }
}

fn failed(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::Worker, message)
}
