use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use protocol::capability::conversation::Start;
use protocol::capability::settings::Effort;
use protocol::model::{AgentConversationId, AgentDescription, InteractionMode, ModelName, RunId};
use protocol::worker::AgentSpec;
use tokio::sync::mpsc;

use crate::conformance::capture::{Entry, Tap};
use crate::conformance::http::Server;
use crate::conformance::scenario::{Failed, Scenario};
use crate::jsonrpc::Dialect;
use crate::{AgentError, AgentOptions, AgentOutput, AgentProcess};

#[async_trait]
pub(crate) trait JsonRpcAgent: Send + Sync {
    fn name(&self) -> &'static str;
    fn dialect(&self) -> Dialect;
    fn description(&self) -> AgentDescription;
    fn model(&self) -> ModelName;

    async fn start(
        &self,
        bin: PathBuf,
        spec: AgentSpec,
        output: mpsc::Sender<AgentOutput>,
        options: AgentOptions,
        tap: Option<Tap>,
    ) -> Result<Arc<dyn AgentProcess>, AgentError>;

    async fn scripted_model(&self, scenario: &'static Scenario) -> std::io::Result<Server>;

    /// `model` is `None` on the real model.
    fn prepare(
        &self,
        room: &Path,
        options: &AgentOptions,
        model: Option<&Server>,
    ) -> std::io::Result<(PathBuf, Vec<(String, String)>)>;

    /// `room` as it's given and as it resolves, in the order a fixture's strings are replaced.
    fn named(&self, room: &Path) -> Vec<(String, String)>;

    /// Replace per-process values the CLI gets afresh on every launch, in both captures and replays.
    fn scrub_launch(&self, _args: &mut [String]) {}

    fn scrub(&self, _entry: &mut Entry) {}

    async fn forget(
        &self,
        bin: &Path,
        options: &AgentOptions,
        work: &Path,
        id: &AgentConversationId,
    ) -> Result<(), Failed>;
}

pub(super) fn spec(
    agent: &dyn JsonRpcAgent,
    scenario: &Scenario,
    run: RunId,
    cwd: &Path,
    start: Start,
    env: Vec<(String, String)>,
) -> Result<AgentSpec, Failed> {
    let description = agent.description();
    let settings = scenario.settings(&description, agent.model(), Effort::Low)?;
    Ok(AgentSpec {
        cli_source: protocol::model::CliSource::Managed,
        chat_id: "conformance".into(),
        run,
        agent: description.kind,
        cwd: cwd.display().to_string(),
        start,
        settings,
        env,
        tools_token: None,
        chat_questions: false,
        server_forms: true,
        login: None,
        repository: None,
        interaction: InteractionMode::Typing,
        browser: false,
        computer: false,
        codex_apps: false,
    })
}
