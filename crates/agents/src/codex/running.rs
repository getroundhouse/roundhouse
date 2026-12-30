use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use process::ProcessRecord;
use protocol::worker::AgentSpec;
use serde_json::Value;
use tokio::io::AsyncWrite;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use tracing::Instrument as _;

use super::rpc::Rpc;
use super::state::Conversation;
use super::{launch, supervise};
use crate::jsonrpc::{REPLY_WAIT, RpcReply};
use crate::run::Run;
use crate::{AgentError, AgentOptions, AgentOutput, AgentProcess, unattended};

pub(super) struct Shared {
    pub(super) questions: crate::ChatQuestions,
    pub(super) rpc: Arc<Rpc>,
    pub(super) state: Mutex<Conversation>,
    /// Set once the thread is, and opened with again as it's given other servers.
    pub(super) opened: Mutex<Option<launch::Opened>>,
    pub(super) tool_servers: tokio::sync::Mutex<super::tool_servers::ToolServers>,
    pub(super) execution: tokio::sync::Mutex<super::execution::Reports>,
    pub(super) controls: tokio::sync::Mutex<()>,
    pub(super) run: Run,
    pub(super) turn_started: watch::Sender<Option<super::state::TurnId>>,
    pub(super) turn_done: watch::Sender<Option<super::state::TurnId>>,
    pub(super) tap: Option<crate::tap::Tap>,
    pub(super) drain_grace: crate::DrainGrace,
}

impl Shared {
    pub(super) fn new(
        stdin: impl AsyncWrite + Unpin + Send + 'static,
        record: ProcessRecord,
        settings: crate::registry::Launch,
        output: mpsc::Sender<AgentOutput>,
        options: &AgentOptions,
        tap: Option<crate::tap::Tap>,
    ) -> Arc<Self> {
        Arc::new(Self {
            questions: options.questions.clone(),
            rpc: Arc::new(Rpc::new(stdin, super::rpc::Dialect::Bare, "Codex", tap.clone())),
            state: Mutex::new(Conversation::new(settings)),
            opened: Mutex::new(None),
            tool_servers: tokio::sync::Mutex::default(),
            execution: tokio::sync::Mutex::default(),
            controls: tokio::sync::Mutex::new(()),
            run: Run::new(record, options.pid_file.clone(), output, options.gone.clone()),
            turn_started: watch::channel(None).0,
            turn_done: watch::channel(None).0,
            tap,
            drain_grace: options.drain_grace,
        })
    }

    /// Asks for something a Cancel needs. Sending it has to fit in the limit for its answer, so a Codex that stops
    /// reading can't hold a Stop up. One not all sent by then goes on being sent, as a prompt does.
    pub(super) async fn ask(&self, method: &'static str, params: Value) -> RpcReply {
        let rpc = Arc::clone(&self.rpc);
        unattended::within(Instant::now() + REPLY_WAIT, async move { rpc.ask(method, params).await }).await
    }
}

pub(super) struct CodexProcess {
    pub(super) shared: Arc<Shared>,
    pub(super) credential: Option<super::credential::Credential>,
}

impl Drop for CodexProcess {
    fn drop(&mut self) {
        self.shared.run.kill_unless_gone();
    }
}

pub async fn spawn(
    spec: AgentSpec,
    output: mpsc::Sender<AgentOutput>,
    options: AgentOptions,
) -> Result<Arc<dyn AgentProcess>, AgentError> {
    let bin = crate::binary::resolve_binary("codex", &[], &options.binary).ok_or_else(|| {
        AgentError::Refused(
            "Could not find the Codex CLI. Install codex, or set ROUNDHOUSE_CODEX_BIN to its path".into(),
        )
    })?;
    spawn_at(bin, spec, output, options).await
}

pub async fn spawn_at(
    bin: PathBuf,
    spec: AgentSpec,
    output: mpsc::Sender<AgentOutput>,
    options: AgentOptions,
) -> Result<Arc<dyn AgentProcess>, AgentError> {
    Ok(start_conversation(&bin, &spec, output, &options, launch::Purpose::Agent, None).await?)
}

#[cfg(any(test, feature = "testing"))]
pub async fn spawn_tapped(
    bin: PathBuf,
    spec: AgentSpec,
    output: mpsc::Sender<AgentOutput>,
    options: AgentOptions,
    tap: crate::conformance::capture::Tap,
) -> Result<Arc<dyn AgentProcess>, AgentError> {
    Ok(start_conversation(&bin, &spec, output, &options, launch::Purpose::Agent, Some(tap)).await?)
}

pub(super) async fn start_conversation(
    bin: &Path,
    spec: &AgentSpec,
    output: mpsc::Sender<AgentOutput>,
    options: &AgentOptions,
    purpose: launch::Purpose<'_>,
    tap: Option<crate::tap::Tap>,
) -> Result<Arc<CodexProcess>, AgentError> {
    let allow_apps = launch::allow_apps(spec, options, purpose);
    if let Some(tap) = &tap {
        let conversation = match &spec.start {
            protocol::capability::conversation::Start::Resume { conversation, .. } => Some(conversation),
            protocol::capability::conversation::Start::New { .. }
            | protocol::capability::conversation::Start::Handoff { .. }
            | protocol::capability::conversation::Start::Fork { .. }
            | protocol::capability::conversation::Start::Import { .. } => None,
        };
        let args: Vec<_> = launch::arguments(options, allow_apps).into_iter().map(str::to_owned).collect();
        tap.launched(conversation.is_some(), conversation, &args);
    }
    let settings = crate::registry::launch(spec)?;
    let process =
        transport(bin, Path::new(&spec.cwd), &spec.env, settings, output, options, allow_apps, spec.server_forms, tap)
            .await?;
    if let Err(error) = launch::conversation(&process.shared, spec, options, purpose).await {
        process.shared.run.stop().await;
        return Err(error);
    }
    Ok(process)
}

#[expect(clippy::too_many_arguments, reason = "internal helper passing the launch parts to transport setup")]
pub(super) async fn open_process(
    bin: &Path,
    cwd: &Path,
    env: &[(String, String)],
    settings: crate::registry::Launch,
    output: mpsc::Sender<AgentOutput>,
    options: &AgentOptions,
    allow_apps: bool,
    tap: Option<crate::tap::Tap>,
) -> Result<Arc<CodexProcess>, AgentError> {
    let (launched, credential) = super::credential::start(bin, cwd, env, options, allow_apps, &output).await?;
    let shared = Shared::new(launched.stdin, launched.record, settings, output, options, tap);
    tokio::spawn(
        supervise::supervise(launched.child, launched.stdout, launched.stderr, shared.clone()).in_current_span(),
    );
    Ok(Arc::new(CodexProcess { shared, credential }))
}

#[expect(clippy::too_many_arguments, reason = "internal helper passing the launch parts to transport setup")]
pub(super) async fn transport(
    bin: &Path,
    cwd: &Path,
    env: &[(String, String)],
    settings: crate::registry::Launch,
    output: mpsc::Sender<AgentOutput>,
    options: &AgentOptions,
    allow_apps: bool,
    server_forms: bool,
    tap: Option<crate::tap::Tap>,
) -> Result<Arc<CodexProcess>, AgentError> {
    let process = open_process(bin, cwd, env, settings, output, options, allow_apps, tap).await?;
    if let Err(error) = launch::initialize(&process.shared, server_forms).await {
        process.shared.run.stop().await;
        return Err(error);
    }
    Ok(process)
}
