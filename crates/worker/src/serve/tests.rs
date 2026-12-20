use std::path::Path;

use process::Program;
use protocol::Build;
use protocol::fixtures::mcp;
use protocol::worker::ForwardMcp;
use serde_json::json;
use tokio::time::Instant;

use super::{Config, Worker};
use crate::{CredentialHelper, Deleter};

pub(super) fn config(dir: &Path) -> Config {
    std::fs::create_dir_all(dir.join("state")).unwrap();
    Config {
        build: Build::UNSTAMPED,
        metrics: None,
        workspaces_root: dir.join("ws"),
        state_dir: dir.join("state"),
        clones_dir: dir.join("clones"),
        home: None,
        clis: agents_managed::AgentClis::new(None, Some("claude".into()), Some("codex".into()), Some("agy".into())),
        scratch_dir: dir.to_path_buf(),
        deleter: Deleter(Program::new("/bin/rm", ["-rf", "--"])),
        // Never run here, since nothing these start asks git for a credential.
        credential_helper: CredentialHelper(Program::new("/bin/false", ["--"])),
        // Never run here, since nothing these start opens a terminal.
        pty_starter: "/bin/false".into(),
        // Never run here, since nothing these start uses apps.
        computer_helper: crate::ComputerHelper(Program::new("/bin/false", Vec::<String>::new())),
        machine: crate::testing::given(),
        refused: None,
        timers: crate::Timers::DEFAULT,
    }
}

#[tokio::test(start_paused = true)]
async fn stopping_releases_a_start_waiting_for_the_hubs_tool_list() {
    let dir = tempfile::tempdir().unwrap();
    let worker = Worker::new(config(dir.path()));
    let start = async {
        let _starting = worker.state.start_lock.lock().await;
        let list = ForwardMcp {
            question_run: None,
            headers: mcp::headers("tools/list", None),
            body: String::from_utf8(mcp::request("tools/list", &json!({}))).unwrap(),
            key: "tools".into(),
        };
        let asked = Instant::now();
        let result = worker.state.asks.forward("s".into(), dir.path(), list).await;
        assert!(result.is_err());
        assert!(asked.elapsed().is_zero(), "the worker waited for the ask to time out");
    };

    tokio::join!(biased; start, worker.stop(None));
}
