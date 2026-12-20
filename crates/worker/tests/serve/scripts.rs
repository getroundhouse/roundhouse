use protocol::worker::{
    ArchiveScript, RepoSource, SetupDone, SetupLog, SetupWorkspace, WorkerOutcome, WorkerRequest, WorkerResponse,
};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

use super::{Worker, config, hello, reply, send, start_worker};

#[tokio::test]
async fn setup_and_archive_append_both_streams_to_the_same_log() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().join("workspace");
    process::testing::repository_with_a_commit(&workspace);
    let path = workspace.to_str().unwrap().to_owned();
    let source = RepoSource::Checkout { path: path.clone() };
    let mut config = config(dir.path(), None);
    config.scratch_dir = dir.path().to_path_buf();
    let Worker { read, mut write, running } = start_worker(config);
    let mut frames = BufReader::new(read).lines();
    let setup = SetupWorkspace {
        source: source.clone(),
        path: path.clone(),
        env: vec![],
        script: Some("echo setup-out; echo setup-err >&2; exit 3".into()),
    };
    send(&mut write, [hello(), WorkerRequest::SetupWorkspace(setup)]).await;
    let outcome = reply(&mut frames, 1).await;
    assert_eq!(outcome, WorkerOutcome::Response(WorkerResponse::SetupDone(SetupDone { code: Some(3) })));

    let archive = ArchiveScript {
        source,
        path: path.clone(),
        env: vec![],
        script: Some("echo archive-out; echo archive-err >&2".into()),
    };
    send(&mut write, [WorkerRequest::ArchiveScript(archive)]).await;
    assert_eq!(reply(&mut frames, 0).await, WorkerOutcome::Response(WorkerResponse::Ok));
    send(&mut write, [WorkerRequest::SetupLog(SetupLog { path })]).await;
    let outcome = reply(&mut frames, 0).await;
    let WorkerOutcome::Response(WorkerResponse::SetupLog(log)) = outcome else { panic!("{outcome:?}") };
    let lines: Vec<_> = log.text.lines().collect();
    assert!(
        lines.ends_with(&[
            "Running the setup script",
            "setup-out",
            "setup-err",
            "The setup script exited with 3",
            "Running the archive script",
            "archive-out",
            "archive-err",
        ]),
        "{lines:?}"
    );
    write.shutdown().await.unwrap();
    running.await.unwrap();
}
