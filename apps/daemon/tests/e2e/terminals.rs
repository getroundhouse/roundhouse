#![cfg(test)]

use std::time::{Duration, Instant};

use client_core::{Connection, OnHub, OpenTerminal};
use process::ProcessRecord;
use protocol::model::{TerminalId, WorkspaceId};
use protocol::paths::AGENTS_DIR;
use protocol::terminal::{TerminalSize, Typed};

use crate::carrying_on::restart;
use crate::support::{self, TestDaemon, is_alive, parent_of, signal, wait_until};

/// Wide enough that the worktree's path fits on one row.
const SIZE: TerminalSize = TerminalSize { cols: 400, rows: 24 };

/// Each terminal's shell is `/bin/sh` here, through a stand-in login shell that reads none of the machine's setup.
fn test_daemon() -> TestDaemon {
    TestDaemon::start_with(vec![("SHELL", process::testing::login_shell().display().to_string())])
}

fn shown_until(open: &OpenTerminal, wanted: &str) -> String {
    shown_when(open, wanted, |shown| shown.contains(wanted))
}

fn shown_when(open: &OpenTerminal, what: &str, done: impl Fn(&str) -> bool) -> String {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut shown = String::new();
    while !done(&shown) {
        if let Some(frame) = open.take_frame() {
            shown = frame.rows.iter().map(|row| row.text()).collect::<Vec<_>>().join("\n");
            continue;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(open.changed().recv_timeout(left).is_ok(), "{what} never came, after {shown:?}");
    }
    shown
}

/// Straight to the hub rather than through the open terminal, which sends nothing for a key before its first picture.
fn type_in(client: &Connection, open: &OpenTerminal, typed: &str) {
    client.terminal_typed(open.id(), Typed::Text { text: typed.to_owned() }).unwrap();
}

/// The quotes keep what's typed, which is shown too, from looking like what it prints.
fn shell_pid(client: &Connection, open: &OpenTerminal) -> u32 {
    type_in(client, open, "echo pi''d:$$:\r");
    printed_pid(open, "pid:")
}

fn printed_pid(open: &OpenTerminal, label: &str) -> u32 {
    let printed = |shown: &str| {
        let (_, after) = shown.rsplit_once(label)?;
        let (pid, _) = after.split_once(':')?;
        pid.parse().ok()
    };
    printed(&shown_when(open, label, |shown| printed(shown).is_some())).unwrap()
}

fn recorded_in_front(daemon: &TestDaemon) -> Option<u32> {
    let instances = std::fs::read_dir(daemon.paths().instances_dir).ok()?;
    let record = |dir: std::path::PathBuf| ProcessRecord::read(&dir.join(AGENTS_DIR).join("terminal-t.front.pid"));
    instances.flatten().find_map(|instance| record(instance.path())).map(|record| record.pid)
}

/// Followed for as long as the hub returned with it is held.
fn open_terminal(daemon: &TestDaemon, client: &Connection, workspace: &WorkspaceId) -> (OnHub, OpenTerminal) {
    let id = TerminalId::from("t");
    client.terminal_open(workspace, &id, SIZE).unwrap();
    let hub = OnHub::connect({
        let paths = daemon.paths();
        let runtime = daemon.runtime().clone();
        move || local_hub::connect_local(&runtime, &paths, "test")
    });
    let open = hub.hub().open_terminal(&id);
    // One that can't be followed says why at once, rather than once the wait gives up.
    wait_until("the terminal to be followed", || {
        let (errors, ended, gone) = (open.take_errors(), open.ended(), client.is_disconnected());
        assert!(
            errors.is_empty() && !ended && !gone,
            "it couldn't be followed: ended {ended}, hub gone {gone}, {errors:?}"
        );
        open.connected()
    });
    (hub, open)
}

fn terminals_open(client: &Connection) -> usize {
    client.records().unwrap().terminals.len()
}

#[test]
fn a_terminal_runs_a_shell_in_its_worktree_until_it_is_closed() {
    let daemon = test_daemon();
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);
    let worktree = support::workspace(&client, &workspace.id).path.unwrap();

    let (_hub, open) = open_terminal(&daemon, &client, &workspace.id);
    type_in(&client, &open, "pwd -P; echo is-$((6*7))\r");
    let shown = shown_until(&open, "is-42");
    let pid = shell_pid(&client, &open);

    let worktree = std::fs::canonicalize(worktree).unwrap();
    assert!(shown.contains(worktree.to_str().unwrap()), "{shown:?}");
    assert_eq!(terminals_open(&client), 1);
    client.terminal_close(open.id()).unwrap();
    wait_until("the terminal to end", || open.ended());
    wait_until("its shell to end", || !is_alive(pid));
    // Once the shell's end has reached the hub, which the close doesn't wait for.
    wait_until("its record to go", || terminals_open(&client) == 0);
}

/// Its client goes as quitting the app does, and its hub restarts as for an update, and neither ends what's running in
/// it.
#[test]
fn a_terminal_outlasts_its_client_and_its_hub() {
    let mut daemon = test_daemon();
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);
    let (hub, open) = open_terminal(&daemon, &client, &workspace.id);
    type_in(&client, &open, "echo before-$((6*7))\r");
    shown_until(&open, "before-42");
    let pid = shell_pid(&client, &open);
    // A restart waits for the workspace's setup to finish, and opening a terminal doesn't, so this does first.
    support::wait_for_setup(&client, &workspace.id);
    drop((open, hub, client));

    restart(&mut daemon);
    daemon.start_hub();
    let client = daemon.client();

    assert!(is_alive(pid), "the restart left the shell running");
    assert_eq!(terminals_open(&client), 1, "the next hub carries on with it");
    let hub = OnHub::connect({
        let paths = daemon.paths();
        let runtime = daemon.runtime().clone();
        move || local_hub::connect_local(&runtime, &paths, "test")
    });
    let open = hub.hub().open_terminal(&"t".into());
    shown_until(&open, "before-42");
    type_in(&client, &open, "echo after-$((7*8))\r");
    shown_until(&open, "after-56");
}

/// The job ignores being hung up on, so it outlasts its shell, and a killed worker can't stop it.
#[test]
fn the_job_a_killed_workers_terminal_ran_in_front_is_stopped() {
    let daemon = test_daemon();
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);
    let (_hub, open) = open_terminal(&daemon, &client, &workspace.id);
    let shell = shell_pid(&client, &open);
    // `sleep` keeps the hangup ignored, and ends by itself, should the test fail before it's stopped.
    type_in(&client, &open, "sh -c 'trap \"\" HUP; echo jo''b:$$:; exec sleep 300'\r");
    let job = printed_pid(&open, "job:");
    wait_until("the job to be recorded", || recorded_in_front(&daemon) == Some(job));

    // The shell's parent is the worker, which runs it in the PTY.
    signal(parent_of(shell), libc::SIGKILL);

    wait_until("the job to be stopped", || !is_alive(job));
}

/// Leave the transfer half written. No code that waits on its bytes can produce either feed.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_and_a_terminal_each_have_a_stream_while_a_transfer_is_stalled() {
    let daemon = test_daemon();
    let client = daemon.client();
    let (workspace, session) = daemon.workspace(&client);
    let terminal = TerminalId::from("terminal");
    client.terminal_open(&workspace.id, &terminal, SIZE).unwrap();

    let address = daemon.paths().data_dir.join(protocol::paths::LOOPBACK_WORKER_ADDRESS_FILE);
    let endpoint = client_endpoint::ClientEndpoint::bind(&local_hub::paired_key().unwrap()).await.unwrap();
    let mut peer = endpoint.dial(&address).await.unwrap();
    let follow = async {
        let (mut stalled, _reply) = peer.connection.open_bi().await.unwrap();
        // The control stream must be first on this connection.
        subscribe(&mut peer, workspace.id, session.id.clone(), terminal.clone(), &mut stalled).await;
        client.session_prompt(&session.id, "say:hello", None).unwrap();
        let chat = peer.connection.accept_uni().await.unwrap();
        let terminal = peer.connection.accept_uni().await.unwrap();
        let (one, two) = tokio::join!(next_update(chat), next_update(terminal));
        assert!(matches!((one, two), (1, 2) | (2, 1)));
        stalled.reset(0u32.into()).unwrap();
    };
    tokio::time::timeout(support::TIMEOUT, follow).await.expect("both subscriptions made progress");
    client.terminal_close(&terminal).unwrap();
}

async fn subscribe(
    peer: &mut client_endpoint::Dialed,
    workspace: protocol::model::WorkspaceId,
    session: protocol::model::SessionId,
    terminal: TerminalId,
    stalled: &mut connection_iroh::SendStream,
) {
    use protocol::client::subscriptions::{Subject, Subscribe, Subscription};
    use protocol::client::{
        CLIENT_PROTOCOL_VERSION, ClientFrame, ClientRequest, ClientResponse, Hello, HubFrame, Outcome,
    };
    use tokio::io::{AsyncBufReadExt as _, BufReader};

    let hello = ClientRequest::Hello(Hello {
        client_7_companion: false,
        durable_retries_v1: false,
        streams: true,
        protocol_version: CLIENT_PROTOCOL_VERSION,
        client: "test".into(),
        oldest_protocol_version: None,
        device: None,
    });
    connection_iroh::write_frame(&mut peer.send, &ClientFrame { id: 1, request: hello }).await.unwrap();
    let reply: HubFrame = connection_iroh::read_frame(&mut peer.recv).await.unwrap();
    assert!(
        matches!(reply, HubFrame::Reply { id: 1, outcome: Outcome::Response(ClientResponse::Hello(answer)) } if answer.streams)
    );
    stalled.write_all(br#"{"method":"attachment_add","#).await.unwrap();
    // A workspace list stays on control. Even enough lists to fill the feed limit shouldn't take a stream
    // from the chat or the terminal. Follow one workspace under distinct IDs to avoid creating dozens.
    let mut start: Vec<_> = (0..connection_rpc::feeds::MAX_FEEDS)
        .map(|i| Subscription::new(i as u64 + 3, Subject::Workspace { id: workspace.clone() }))
        .collect();
    start.extend([
        Subscription::new(1, Subject::Session { id: session, from: None }),
        Subscription::new(2, Subject::Terminal { id: terminal }),
    ]);
    let request = ClientRequest::Subscribe(Subscribe { start, stop: vec![] });
    connection_iroh::write_frame(&mut peer.send, &ClientFrame { id: 2, request }).await.unwrap();
    let mut lines = BufReader::new(&mut peer.recv).lines();
    let mut lists = 0;
    loop {
        let line = lines.next_line().await.unwrap().unwrap();
        match protocol::frame::decode::<HubFrame>(line.as_bytes()).unwrap() {
            HubFrame::Listed { subscription_id: 3.., .. } => lists += 1,
            HubFrame::Notice { subscription_id: 3.., .. } => {}
            HubFrame::Reply { id: 2, outcome: Outcome::Response(ClientResponse::Subscribed(answer)) } => {
                assert!(answer.refused.is_empty());
                assert_eq!(lists, connection_rpc::feeds::MAX_FEEDS);
                return;
            }
            other => panic!("unexpected frame on control: {other:?}"),
        }
    }
}

async fn next_update(stream: connection_iroh::RecvStream) -> u64 {
    use protocol::client::HubFrame;
    use tokio::io::{AsyncBufReadExt as _, BufReader};
    let mut lines = BufReader::new(stream).lines();
    while let Some(line) = lines.next_line().await.unwrap() {
        let frame: HubFrame = protocol::frame::decode(line.as_bytes()).unwrap();
        if matches!(frame, HubFrame::Event { subscription_id: 1, .. }) {
            return 1;
        }
        if matches!(frame, HubFrame::TerminalPicture { subscription_id: 2, .. }) {
            return 2;
        }
    }
    panic!("a feed ended before its first update")
}
