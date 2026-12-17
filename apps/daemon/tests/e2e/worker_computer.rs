//! The agent and helper are stand-ins. Each permission travels over the worker's admitted connection.

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agents::testing::Process;
use hub::{Hub, WorkerLinkV7};
use hub_endpoint::HubEndpoint;
use process::Program;
use protocol::model::{HubSettingsChange, InstanceId, RunId, SessionId, SessionStatus};
use protocol::worker::ToolsToken;
use protocol::worker::connection::StopOutcome;
use serde_json::{Value, json};
use test_hub::TestHub;
use worker::{ComputerHelper, TestToolsV7};

use crate::worker_reconnect::rebind;
use crate::worker_seven::{BUILD, Running, WITHIN, accept, listen, next, start, ticket, within};

const STAND_IN: &str = env!("CARGO_BIN_FILE_COMPUTER_HELPER_STANDIN_computer_helper_standin");
const RUN: RunId = RunId::new(41);

struct Example {
    dir: tempfile::TempDir,
    records: PathBuf,
    test: TestHub,
    instance: InstanceId,
    chat: SessionId,
}

impl Example {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let records = dir.path().join("helpers");
        std::fs::create_dir(&records).unwrap();
        let test = TestHub::new();
        let workspace = test.workspace(&test.project("sample"), "alder");
        let instance = test.workspace_record(&workspace).instance_id;
        let chat = test.chat(&workspace, SessionStatus::Idle, vec![]);
        test.update_hub_settings(|settings| settings.computer_on = Some(true));
        Self { dir, records, test, instance, chat }
    }

    fn hub(&self) -> &Arc<Hub> {
        self.test.hub()
    }

    async fn dial(&self, helper: Program) -> (Running, HubEndpoint, WorkerLinkV7, TestToolsV7) {
        let dir = self.dir.path();
        let listener = listen(dir).await;
        let given = ticket(self.hub(), &listener, &self.instance).await;
        let mut worker = start(given, dir, BUILD).await;
        let link = accept(self.hub(), &listener).await.unwrap();
        next(&mut worker.connected).await;
        let tools = TestToolsV7::new(
            worker.connected.clone(),
            ComputerHelper(helper),
            process::testing::git_environment().given(),
            self.records.clone(),
        );
        self.hub().seed_worker_v7_run(&self.chat, &link, RUN).await.unwrap();
        (worker, listener, link, tools)
    }

    fn launch(&self, tools: &TestToolsV7, run: RunId) -> (ToolsToken, impl Drop + use<>) {
        tools.launch(self.chat.clone(), run, Arc::new(Process::default()))
    }

    async fn helpers_gone(&self) {
        waiting::task::until(WITHIN, "the helpers to exit", || {
            std::fs::read_dir(&self.records).unwrap().next().is_none()
        })
        .await;
    }
}

async fn call(tools: &TestToolsV7, token: &ToolsToken, name: &str, arguments: Value) -> (bool, String) {
    let (status, bytes) = tools.post(token, name, arguments, || {}).await.unwrap();
    assert_eq!(status, 200);
    let reply: Value = serde_json::from_slice(&bytes).unwrap();
    let result = &reply["result"];
    (result["isError"].as_bool().unwrap(), result["content"][0]["text"].as_str().unwrap().to_owned())
}

async fn open(tools: &TestToolsV7, token: &ToolsToken) -> (bool, String) {
    call(tools, token, "open_app", json!({"app": "Notes"})).await
}

async fn windows(tools: &TestToolsV7, token: &ToolsToken) -> usize {
    let (error, text) = call(tools, token, "list_windows", json!({})).await;
    assert!(!error, "{text}");
    text.matches("- window").count()
}

async fn finish(link: WorkerLinkV7, worker: Running, listener: HubEndpoint) {
    assert_eq!(link.shutdown().await, Ok(StopOutcome::Stopping));
    worker.task.await.unwrap().unwrap();
    listener.close().await;
}

#[test]
fn each_computer_call_needs_the_launch_token_its_run_and_the_current_setting() {
    let e = Example::new();
    let client = e.test.connect("settings").unwrap();
    within(async {
        let (worker, listener, link, tools) = e.dial(Program::new(STAND_IN, ["ready"])).await;
        let (token, _lease) = e.launch(&tools, RUN);
        let session = ToolsToken::new("session");
        let denied = tools.post(&session, "open_app", json!({"app":"Notes"}), || panic!("read the body")).await;
        assert_eq!(denied.unwrap().0, 401);

        let (error, answer) = open(&tools, &token).await;
        assert!(!error && answer.contains("Opened Notes"), "{answer}");
        let newer = RunId::new(42);
        e.hub().seed_worker_v7_run(&e.chat, &link, newer).await.unwrap();
        let (error, answer) = call(&tools, &token, "open_app", json!({"app":"Notes", "run":42})).await;
        assert!(error && answer.contains("couldn't confirm this chat's run"), "{answer}");
        e.hub().seed_worker_v7_run(&e.chat, &link, RUN).await.unwrap();
        assert_eq!(windows(&tools, &token).await, 1);
        let change = HubSettingsChange { computer_on: Some(false), ..HubSettingsChange::default() };
        tokio::task::spawn_blocking(move || client.hub_configure(change)).await.unwrap().unwrap();
        let (error, answer) = open(&tools, &token).await;
        assert!(error && answer.contains("Computer use is off"), "{answer}");
        e.helpers_gone().await;
        finish(link, worker, listener).await;
    });
}

#[test]
fn revoking_the_workers_key_is_a_refusal_even_on_the_same_connection() {
    let e = Example::new();
    within(async {
        let (worker, listener, link, tools) = e.dial(Program::new(STAND_IN, ["ready"])).await;
        let (token, _lease) = e.launch(&tools, RUN);
        assert!(!open(&tools, &token).await.0);
        e.hub().store().forget_dialing_worker(&e.instance).unwrap();
        let (error, answer) = open(&tools, &token).await;
        assert!(error && answer.contains("no longer has access"), "{answer}");
        e.helpers_gone().await;
        worker.task.abort();
        drop(worker.task.await);
        drop(link);
        listener.close().await;
    });
}

#[test]
fn replacing_the_launch_during_a_body_or_a_permission_wait_protects_the_next_helper() {
    let e = Example::new();
    let client = e.test.connect("settings").unwrap();
    within(async {
        let (worker, listener, link, tools) = e.dial(Program::new(STAND_IN, ["ready"])).await;
        let (old, lease) = e.launch(&tools, RUN);
        let (allow, send_allow) = tools.pause_after_reply();
        let mut allowed = std::pin::pin!(open(&tools, &old));
        tokio::select! {
            answer = &mut allowed => panic!("{answer:?}"),
            ok = allow => ok.unwrap(),
        }
        let client = tokio::task::spawn_blocking(move || {
            let change = HubSettingsChange { computer_on: Some(false), ..HubSettingsChange::default() };
            client.hub_configure(change).unwrap();
            client
        })
        .await
        .unwrap();
        let (refuse, send_refusal) = tools.pause_after_reply();
        let mut refused = std::pin::pin!(open(&tools, &old));
        tokio::select! {
            answer = &mut refused => panic!("{answer:?}"),
            ok = refuse => ok.unwrap(),
        }

        let change = HubSettingsChange { computer_on: Some(true), ..HubSettingsChange::default() };
        tokio::task::spawn_blocking(move || client.hub_configure(change)).await.unwrap().unwrap();
        let run = RunId::new(42);
        e.hub().seed_worker_v7_run(&e.chat, &link, run).await.unwrap();
        let mut replacement = None;
        let (_, body) = tools
            .post(&old, "open_app", json!({"app":"Notes"}), || {
                replacement = Some(e.launch(&tools, run));
            })
            .await
            .unwrap();
        let (new, _new_lease) = replacement.unwrap();
        assert!(String::from_utf8_lossy(&body).contains("isn't running"));
        drop(lease);
        assert!(!open(&tools, &new).await.0);

        send_allow.send(()).unwrap();
        send_refusal.send(()).unwrap();
        let (error, answer) = allowed.await;
        assert!(error && answer.contains("isn't running"), "{answer}");
        let (error, answer) = refused.await;
        assert!(error && answer.contains("Computer use is off"), "{answer}");
        assert_eq!(windows(&tools, &new).await, 1);
        finish(link, worker, listener).await;
    });
}

#[test]
fn losing_a_permission_reply_leaves_the_helper_and_only_a_new_call_can_use_the_new_port() {
    let e = Example::new();
    within(async {
        let (mut worker, listener, link, tools) = e.dial(Program::new(STAND_IN, ["ready"])).await;
        let (token, lease) = e.launch(&tools, RUN);
        assert!(!open(&tools, &token).await.0);
        let (allowed, _hold) = link.pause_computer_reply();
        let mut pending = std::pin::pin!(open(&tools, &token));
        tokio::select! {
            answer = &mut pending => panic!("{answer:?}"),
            ok = allowed => assert!(ok.unwrap()),
        }
        let moved = rebind(e.dir.path()).await;
        assert!(worker.endpoint.moved_to(&moved.address().await).unwrap());
        drop(link);
        let again = accept(e.hub(), &moved).await.unwrap();
        next(&mut worker.connected).await;
        let (error, answer) = pending.await;
        assert!(error && answer.contains("peer disconnected"), "{answer}");

        // Reconnecting precedes the hub associating this run with the new link.
        let (error, answer) = open(&tools, &token).await;
        assert!(error && answer.contains("couldn't confirm this chat's run"), "{answer}");
        e.hub().seed_worker_v7_run(&e.chat, &again, RUN).await.unwrap();
        assert_eq!(windows(&tools, &token).await, 1);
        listener.close().await;
        finish(again, worker, moved).await;
        assert!(open(&tools, &token).await.0);
        drop(lease);
        e.helpers_gone().await;
    });
}

fn held(dir: &Path) -> Program {
    Program::new(STAND_IN, ["held", dir.to_str().unwrap()])
}

#[test]
fn a_helper_that_finishes_starting_after_shutdown_gets_no_action() {
    let e = Example::new();
    within(async {
        let dir = e.dir.path();
        let (worker, listener, link, tools) = e.dial(held(dir)).await;
        let (token, _lease) = e.launch(&tools, RUN);
        let opening = open(&tools, &token);
        let shutdown = async {
            waiting::task::until(WITHIN, "the helper to start", || dir.join("asked").exists()).await;
            finish(link, worker, listener).await;
            std::fs::write(dir.join("answer"), "").unwrap();
        };
        let ((error, answer), ()) = tokio::join!(opening, shutdown);
        assert!(error && answer.contains("worker lost its hub"), "{answer}");
        e.helpers_gone().await;
    });
}

#[test]
fn losing_the_link_drops_an_action_waiting_behind_one_already_sent() {
    let e = Example::new();
    within(async {
        let (mut worker, listener, link, tools) = e.dial(Program::new(STAND_IN, ["ready"])).await;
        let (token, _lease) = e.launch(&tools, RUN);
        let dir = e.dir.path();
        // Lose the local reply after dispatch. The helper can still finish that first action.
        let first = json!({"app":format!("held {}", dir.display())});
        tokio::select! {
            answer = call(&tools, &token, "open_app", first) => panic!("{answer:?}"),
            () = waiting::task::until(WITHIN, "the first action to reach the helper", || dir.join("asked").exists()) => {}
        }
        let mut second = std::pin::pin!(open(&tools, &token));
        tokio::select! {
            answer = &mut second => panic!("{answer:?}"),
            () = tools.queued() => {}
        }
        drop(link);
        let current = accept(e.hub(), &listener).await.unwrap();
        next(&mut worker.connected).await;
        e.hub().seed_worker_v7_run(&e.chat, &current, RUN).await.unwrap();
        std::fs::write(dir.join("answer"), "").unwrap();
        let (error, answer) = second.await;
        assert!(error && answer.contains("withdrawn before it reached the helper"), "{answer}");
        assert_eq!(windows(&tools, &token).await, 1);
        finish(current, worker, listener).await;
    });
}
