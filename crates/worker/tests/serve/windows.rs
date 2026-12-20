use protocol::terminal::TerminalSize;
use protocol::worker::{RemoveWorkspace, RepoSource, TerminalStart, WorkerOutcome, WorkerRequest, WorkerResponse};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

use super::{Worker, config, hello, reply, send, start_worker};

#[tokio::test]
async fn archiving_releases_the_worktree_held_by_its_windows_shell() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    let mut config = config(dir.path(), None);
    let mut machine = process::testing::git_environment();
    let cmd = std::path::PathBuf::from(machine.get("SYSTEMROOT").unwrap()).join("System32/cmd.exe");
    machine.set("ComSpec", cmd);
    config.machine = machine.given();
    let Worker { read, mut write, running } = start_worker(config);
    let mut frames = BufReader::new(read).lines();
    let path = workspace.to_str().unwrap().to_owned();
    let start = TerminalStart {
        terminal: "shell".into(),
        size: TerminalSize { cols: 80, rows: 24 },
        cwd: path.clone(),
        env: vec![],
        opened_at_ms: 0,
    };
    send(&mut write, [hello(), WorkerRequest::TerminalStart(start)]).await;
    assert_eq!(reply(&mut frames, 1).await, WorkerOutcome::Response(WorkerResponse::Ok));
    let source = RepoSource::Checkout { path: dir.path().join("missing").to_str().unwrap().to_owned() };
    // Opening the terminal made .context, so the missing checkout requires confirmation.
    let remove = RemoveWorkspace { source, path, force: true, own: None };

    send(&mut write, [WorkerRequest::RemoveWorkspace(remove)]).await;
    let outcome = reply(&mut frames, 0).await;

    assert_eq!(outcome, WorkerOutcome::Response(WorkerResponse::Ok));
    assert!(!workspace.exists());
    write.shutdown().await.unwrap();
    running.await.unwrap();
}
