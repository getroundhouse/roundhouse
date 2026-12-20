use std::path::{Path, PathBuf};

use protocol::capability::conversation::Start;
use protocol::model::AgentKind;
use protocol::worker::{WorkerOutcome, WorkerRequest, WorkerResponse};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

use super::{Worker, agent_start, config, hello, reply, send, start_worker};

#[tokio::test]
async fn codex_commands_are_given_the_workspaces_real_temporary_folder() {
    let root = tempfile::tempdir().unwrap();
    let worktree = root.path().join("project");
    std::fs::create_dir(&worktree).unwrap();
    std::fs::write(worktree.join("native-script.json"), "[]").unwrap();
    let mut config = config(root.path(), None);
    let codex = PathBuf::from(env!("CARGO_BIN_FILE_NATIVE_STANDIN_native_standin"));
    config.clis = agents_managed::AgentClis::new(None, None, Some(codex), None);
    let Worker { read, mut write, running } = start_worker(config);
    let mut frames = BufReader::new(read).lines();
    let mut spec = agent_start("s", &worktree, None);
    spec.agent = AgentKind::Codex;
    spec.start = Start::New { conversation: None };
    spec.settings = protocol::capability::settings::Settings {
        model: Some(protocol::model::ModelName::named("gpt-6-luna")),
        effort: Some(protocol::capability::settings::Effort::Low),
        ..agents::codex::description().defaults(None)
    };

    send(&mut write, [hello(), WorkerRequest::AgentStart(spec)]).await;
    let outcome = reply(&mut frames, 1).await;
    assert!(matches!(outcome, WorkerOutcome::Response(WorkerResponse::AgentStarted(_))), "{outcome:?}");

    let requests = std::fs::read_to_string(worktree.join("native-requests.jsonl")).unwrap();
    let mut requests = requests.lines().map(|line| serde_json::from_str::<Value>(line).unwrap());
    let start = requests.find(|request| request["method"] == "thread/start").unwrap();
    let directory = start["params"]["config"]["shell_environment_policy.set.TMPDIR"].as_str().unwrap();
    let directory = Path::new(directory);
    assert!(directory.is_absolute() && directory.is_dir() && !directory.starts_with(&worktree));
    write.shutdown().await.unwrap();
    running.await.unwrap();
}
