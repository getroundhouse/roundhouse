//! A worker an earlier build left listening on a socket, reached through `worker --attach`. This build starts none, so
//! a stand-in is that worker.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::Instant;

use process::ProcessRecord;
use process::testing::WholeEnvironment;
use protocol::frame;
use protocol::paths::{WORKER_RECORD_FILE, WORKER_SOCKET_FILE};
use protocol::worker::{
    Hello, WORKER_PROTOCOL_VERSION, WorkerCall, WorkerFrame, WorkerOutcome, WorkerRequest, WorkerResponse,
};

use crate::support::{TIMEOUT, is_alive, wait_until};

struct Attached {
    command: Child,
    /// Each line the worker sends, read on a separate thread, so a wait for one gives up rather than waiting for ever.
    lines: mpsc::Receiver<String>,
}

impl Attached {
    fn attach_in(workspaces_root: &Path, state_dir: &Path) -> Self {
        let mut command = WholeEnvironment::for_a_test(&state_dir.with_file_name("home"))
            .command(crate::support::test_worker())
            .args(["worker", "--attach", "--workspaces-root"])
            .arg(workspaces_root)
            .arg("--state-dir")
            .arg(state_dir)
            .arg("--clones-dir")
            .arg(workspaces_root.with_file_name("clones"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let (read, lines) = mpsc::channel();
        let sent = BufReader::new(command.stdout.take().unwrap());
        std::thread::spawn(move || {
            for line in sent.lines().map_while(Result::ok) {
                if read.send(line).is_err() {
                    return;
                }
            }
        });
        Self { command, lines }
    }

    /// Passes over what the worker's watches find of the branches, which a watch an earlier hub asked for sends
    /// whenever they change.
    fn call(&mut self, id: u64, request: WorkerRequest) -> WorkerOutcome {
        self.command.stdin.as_mut().unwrap().write_all(&frame::encode(&WorkerCall { id, request }).unwrap()).unwrap();
        let not_the_branches = |frame| {
            (!matches!(frame, WorkerFrame::Branches { .. } | WorkerFrame::ChildBranches { .. })).then_some(frame)
        };
        match self.frame_until(&format!("the reply to {id}"), not_the_branches) {
            WorkerFrame::Reply { id: answering, outcome } if answering == id => outcome,
            other => panic!("expected the reply to {id}, got {other:?}"),
        }
    }

    fn frame_until<T>(&mut self, what: &str, wanted: impl Fn(WorkerFrame) -> Option<T>) -> T {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let line = self.lines.recv_timeout(deadline.saturating_duration_since(Instant::now()));
            let line = line.unwrap_or_else(|e| panic!("timed out waiting for {what}: {e}"));
            if let Some(found) = wanted(frame::decode(line.as_bytes()).unwrap()) {
                return found;
            }
        }
    }

    fn hello(&mut self, keep_running_without_hub: bool) {
        let hello = WorkerRequest::Hello(Hello {
            durable_retries_v1: false,
            streams: false,
            protocol_version: WORKER_PROTOCOL_VERSION,
            oldest_protocol_version: None,
            metrics_v1: false,
            keep_running_without_hub,
        });
        let answer = self.call(1, hello);
        assert!(matches!(answer, WorkerOutcome::Response(WorkerResponse::Hello(_))), "{answer:?}");
    }

    fn close(mut self) {
        drop(self.command.stdin.take());
        assert!(self.command.wait().unwrap().success());
    }
}

/// Starts the earlier build's worker listening, as that build's `--attach` started it. Returns the running worker's
/// record once the socket exists.
pub(crate) fn start_listening(daemon: &Path, workspaces_root: &Path, state_dir: &Path) -> ProcessRecord {
    use std::os::unix::process::CommandExt as _;
    let mut started = WholeEnvironment::for_a_test(&state_dir.with_file_name("home"))
        .command(crate::support::earlier_worker())
        .arg(daemon)
        .arg("--workspaces-root")
        .arg(workspaces_root)
        .arg("--state-dir")
        .arg(state_dir)
        .arg("--clones-dir")
        .arg(workspaces_root.with_file_name("clones"))
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // Should it stop while the test runs, so it isn't left a zombie.
    std::thread::spawn(move || started.wait());
    let socket = state_dir.join(WORKER_SOCKET_FILE);
    let record = state_dir.join(WORKER_RECORD_FILE);
    waiting::thread::until_ok(TIMEOUT, || {
        if !socket.exists() {
            return Err("timed out waiting for the worker's socket");
        }
        // The stand-in can bind the socket before its worker replaces the stopped worker's record.
        ProcessRecord::read(&record)
            .filter(ProcessRecord::is_running)
            .ok_or("timed out waiting for the listening worker to record itself")
    })
}

#[test]
fn attach_reaches_a_worker_an_earlier_build_left_listening() {
    let dir = tempfile::tempdir().unwrap();
    let (workspaces, instance) = (dir.path().join("workspaces"), dir.path().join("instance"));
    let worker = start_listening(crate::support::test_worker(), &workspaces, &instance);

    let mut attached = Attached::attach_in(&workspaces, &instance);
    attached.hello(true);
    let stopped = attached.call(2, WorkerRequest::Stop);
    attached.close();

    assert_eq!(stopped, WorkerOutcome::Response(WorkerResponse::Ok));
    wait_until("the worker to stop", || !is_alive(worker.pid));
}

#[test]
fn attach_starts_no_worker_where_none_listens() {
    let dir = tempfile::tempdir().unwrap();
    let attached = Attached::attach_in(&dir.path().join("workspaces"), &dir.path().join("instance"));

    let mut command = attached.command;
    let exited = command.wait().unwrap();

    assert!(!exited.success(), "{exited:?}");
    assert!(!dir.path().join("instance").join(WORKER_RECORD_FILE).exists(), "no worker started");
}
