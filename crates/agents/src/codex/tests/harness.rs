#![cfg(test)]
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use protocol::capability::conversation::Start;
use protocol::event::EventBody;
use protocol::model::{AgentKind, RunId};
use protocol::worker::AgentSpec;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::codex::launch::Purpose;
use crate::codex::running::{CodexProcess, start_conversation};
use crate::{AgentOptions, AgentOutput, ToolServers};

pub(super) fn program() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_FILE_NATIVE_STANDIN_native_standin"))
}

pub(super) struct Harness {
    pub(super) room: tempfile::TempDir,
    pub(super) rx: mpsc::Receiver<AgentOutput>,
    pub(super) launch: JoinHandle<Arc<CodexProcess>>,
}

impl Harness {
    pub(super) fn new(rules: &Value) -> Self {
        Self::with_tools(rules, None)
    }

    pub(super) fn with_tools(rules: &Value, tools: Option<ToolServers>) -> Self {
        Self::with_options(rules, AgentOptions { tools, ..AgentOptions::default() })
    }

    /// Its pid file is the room's.
    pub(super) fn with_options(rules: &Value, options: AgentOptions) -> Self {
        Self::starting(rules, options, Start::New { conversation: None })
    }

    pub(super) fn starting(rules: &Value, options: AgentOptions, start: Start) -> Self {
        Self::with_spec(rules, options, |spec| spec.start = start)
    }

    pub(super) fn with_spec(rules: &Value, options: AgentOptions, edit: impl FnOnce(&mut AgentSpec)) -> Self {
        let room = tempfile::tempdir().unwrap();
        let bin = program();
        std::fs::write(room.path().join("native-script.json"), serde_json::to_vec(rules).unwrap()).unwrap();
        let settings = protocol::capability::settings::Settings {
            model: Some(protocol::model::ModelName::named("gpt-6-luna")),
            effort: Some(protocol::capability::settings::Effort::Low),
            ..crate::codex::description().defaults(None)
        };
        let mut spec = AgentSpec {
            cli_source: protocol::model::CliSource::Managed,
            session_id: "test".into(),
            run: RunId::new(1),
            agent: AgentKind::Codex,
            cwd: room.path().to_string_lossy().into_owned(),
            start: Start::New { conversation: None },
            settings,
            env: Vec::new(),
            tools_token: None,
            chat_questions: false,
            login: None,
            repository: None,
            interaction: protocol::model::InteractionMode::Typing,
            browser: false,
            computer: false,
            codex_apps: false,
        };
        edit(&mut spec);
        let options = AgentOptions { pid_file: Some(room.path().join("pid")), ..options };
        let (tx, rx) = mpsc::channel(1024);
        let launch =
            tokio::spawn(
                async move { start_conversation(&bin, &spec, tx, &options, Purpose::Agent, None).await.unwrap() },
            );
        Self { room, rx, launch }
    }

    pub(super) async fn request(&mut self, method: &str) -> Value {
        loop {
            if let AgentOutput::Event { body: EventBody::AgentOther { kind, .. }, raw: Some(raw), .. } =
                self.next().await
                && kind == "test/request"
            {
                let value: Value = serde_json::from_str(&raw).unwrap();
                if value["params"]["method"] == method {
                    return value["params"].clone();
                }
            }
        }
    }

    pub(super) async fn next(&mut self) -> AgentOutput {
        tokio::time::timeout(Duration::from_secs(10), self.rx.recv()).await.unwrap().unwrap()
    }

    pub(super) async fn started(&mut self) -> Arc<CodexProcess> {
        tokio::time::timeout(Duration::from_secs(10), &mut self.launch).await.unwrap().unwrap()
    }
}
