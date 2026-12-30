#![cfg(test)]

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use client_core::{Connection, OnHub};
use hub::{Timers, Watchers};
#[cfg(unix)]
use local_hub::Daemon;
use process::testing::WholeEnvironment;
pub(crate) use process::testing::git;
use protocol::capability::approvals::ApprovalMode;
use protocol::client::chat_controls::{ChatControlState, ChatStatus};
use protocol::event::{ChatEvent, ContentBlock, EventBody};
use protocol::model::{AgentKind, ChatId, Seq, Workspace, WorkspaceId};
use protocol::paths::Paths;
use stand_ins::fake_agent;
use tempfile::TempDir;

use super::processes::Hub;
use super::stand_ins;

pub(crate) const TIMEOUT: Duration = waiting::LIMIT;

pub(crate) struct TestDaemon {
    pub(crate) dir: TempDir,
    pub(crate) hub: Option<Hub>,
    /// What every hub this starts runs in, and so its workers. A test about a time limit sets the timers here.
    pub(crate) env: WholeEnvironment,
    // Dropped last so the runtime can drive connection teardown.
    pub(crate) runtime: client_dial::ClientRuntime,
}

fn keep_this_processs_client_key_apart() {
    static KEYS: std::sync::Once = std::sync::Once::new();
    KEYS.call_once(|| {
        // Left, as the process ends with its tests, in the temporary directory they all use.
        let dir = Box::leak(Box::new(process::testing::tmp_dir("keys-")));
        local_hub::use_client_keys(local_hub::ClientKeys::in_file_at(dir.path().join("cli.key")));
    });
}

impl TestDaemon {
    pub(crate) fn start() -> TestDaemon {
        TestDaemon::start_with(Vec::new())
    }

    pub(crate) fn start_with(env: Vec<(&'static str, String)>) -> TestDaemon {
        let mut daemon = TestDaemon::prepared_with(env);
        daemon.start_hub();
        daemon
    }

    pub(crate) fn prepared() -> TestDaemon {
        TestDaemon::prepared_with(Vec::new())
    }

    pub(crate) fn prepared_with(env: Vec<(&'static str, String)>) -> TestDaemon {
        let daemon = TestDaemon::unstarted(env);
        // So its first hub opens a migrated store rather than running every migration on nothing.
        hub::store::give_a_migrated_database(&daemon.paths());
        daemon
    }

    #[cfg(unix)]
    pub(crate) fn start_from_nothing() -> TestDaemon {
        let mut daemon = TestDaemon::unstarted(Vec::new());
        daemon.start_hub();
        daemon
    }

    fn unstarted(env: Vec<(&'static str, String)>) -> TestDaemon {
        keep_this_processs_client_key_apart();
        let dir = process::testing::tmp_dir("ah-");
        let mut hubs = hub_environment(dir.path());
        for (name, value) in env {
            hubs.set(name, value);
        }
        let runtime = client_dial::ClientRuntime::new("daemon-test-client").unwrap();
        let daemon = TestDaemon { dir, hub: None, env: hubs, runtime };
        process::testing::repository_with_a_commit(&daemon.repo());
        daemon
    }

    pub(crate) fn runtime(&self) -> &tokio::runtime::Handle {
        self.runtime.handle()
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    pub(crate) fn repo(&self) -> PathBuf {
        self.path("repo")
    }

    pub(crate) fn paths(&self) -> Paths {
        protocol::paths::resolve(|name| match name {
            protocol::paths::ENV_HOME => Some(self.path("home").to_str().unwrap().to_string()),
            protocol::paths::ENV_WORKSPACES => Some(self.path("workspaces").to_str().unwrap().to_string()),
            _ => None,
        })
        .unwrap()
    }

    pub(crate) fn agent_state(&self) -> PathBuf {
        self.path("agent-state")
    }

    /// The servers the agent was last launched with, by name.
    pub(crate) fn last_given_servers(&self) -> Vec<String> {
        let told = std::fs::read(self.agent_state().join("last-mcp-config")).unwrap();
        let told: serde_json::Value = serde_json::from_slice(&told).unwrap();
        let mut given: Vec<_> = told["mcpServers"].as_object().unwrap().keys().cloned().collect();
        // Sorted, since a hub of a build with other features can write them in another order.
        given.sort();
        given
    }

    pub(crate) fn command(&self) -> Command {
        self.command_at(crate::support::daemon())
    }

    pub(crate) fn command_at(&self, exe: &Path) -> Command {
        let log = File::options().create(true).append(true).open(self.hub_log()).unwrap();
        let mut command = self.env.command(exe);
        command.arg("hub").stdout(Stdio::null()).stderr(log);
        command
    }

    #[cfg(unix)]
    pub(crate) fn daemon_at(&self, path: impl Into<PathBuf>) -> Daemon {
        Daemon::in_place(path).in_environment(self.env.vars())
    }

    /// Beside its data rather than in it, since making the hub's directory first would leave it as open as this user's
    /// other files.
    pub(crate) fn hub_log(&self) -> PathBuf {
        self.path("hub.log")
    }

    pub(crate) fn start_hub(&mut self) {
        self.start_hub_with(&[]);
    }

    pub(crate) fn start_hub_with(&mut self, args: &[&str]) {
        let (paths, log) = (self.paths(), self.hub_log());
        let logged_before = std::fs::metadata(&log).map_or(0, |log| log.len());
        let hub = self.hub.insert(self.command().args(args).spawn().unwrap().into());
        wait_until("the hub to accept connections", || {
            if let Some(status) = hub.try_wait().unwrap() {
                let logged = std::fs::read(&log).unwrap_or_default();
                let own = logged.get(usize::try_from(logged_before).unwrap()..).unwrap_or_default();
                panic!(
                    "the hub exited with {status} before it accepted a connection:\n{}",
                    String::from_utf8_lossy(own)
                );
            }
            local_hub::connect_local(self.runtime.handle(), &paths, "test").is_ok()
        });
    }

    pub(crate) fn client(&self) -> Connection {
        local_hub::connect_local(self.runtime.handle(), &self.paths(), "test").unwrap()
    }

    /// Connects again by itself whenever the connection goes, for as long as it's held.
    pub(crate) fn hub(&self) -> OnHub {
        let hub = OnHub::connect({
            let paths = self.paths();
            let runtime = self.runtime.handle().clone();
            move || local_hub::connect_local(&runtime, &paths, "test")
        });
        wait_until("the hub to be caught up on", || hub.hub().caught_up());
        hub
    }

    pub(crate) fn hub_pid(&self) -> u32 {
        self.hub.as_ref().unwrap().id()
    }

    pub(crate) fn workspace(&self, client: &Connection) -> (Workspace, ChatControlState) {
        self.workspace_in_mode(client, None)
    }

    pub(crate) fn workspace_planning(&self, client: &Connection) -> (Workspace, ChatControlState) {
        self.workspace_in_mode(client, Some(protocol::fixtures::plan_mode()))
    }

    fn workspace_in_mode(
        &self,
        client: &Connection,
        initial_mode: Option<ApprovalMode>,
    ) -> (Workspace, ChatControlState) {
        let repo = test_hub::add_checkout(client, &self.repo());
        let draft = protocol::model::NewWorkspaceDraftToKeep {
            project_id: Some(repo.id),
            agent: Some(AgentKind::Claude),
            mode: initial_mode,
            ..Default::default()
        };
        let made = test_hub::create_from_draft(client, draft).unwrap();
        (made.workspace, test_hub::listed_chat(client, &made.first_chat))
    }
}

/// The hub's environment, with its own home, so a real ~/.conductor/settings.toml or `gh` login can't change what
/// these tests do.
fn hub_environment(dir: &Path) -> WholeEnvironment {
    let (timers, short) = Timers::FOR_TESTS.env();
    let (watchers, none) = Watchers::NONE.env();
    let (worker_timers, worker_short) = worker::Timers::FOR_TESTS.env();
    let mut environment = WholeEnvironment::for_a_test(&dir.join("user-home"));
    environment
        // Ahead of the person's `gh`. A test that has `gh` answer, as `support::gh` does, puts its own ahead of this
        // one.
        .put_first_on_path(process::testing::logged_out_gh())
        .set(protocol::testing::ENV_TEST_WORKER, stand_ins::test_worker())
        .set(protocol::paths::ENV_HOME, dir.join("home"))
        .set(protocol::paths::ENV_WORKSPACES, dir.join("workspaces"))
        // The worker's credential steps too, since a hub that times out after hello can only say that no reply came.
        .set(protocol::paths::ENV_LOG, "info,hub=debug,github=debug,worker::git_credential=debug")
        .set("ROUNDHOUSE_CLAUDE_BIN", fake_agent())
        // Tests that don't configure Codex or Antigravity shouldn't download managed CLIs from the internet.
        .set(protocol::paths::ENV_CODEX_BIN, dir.join("no-codex"))
        .set(protocol::paths::ENV_ANTIGRAVITY_BIN, dir.join("no-antigravity"))
        .set("FAKE_CLAUDE_STATE", dir.join("agent-state"))
        // So an agent started again doesn't sit through the CLI's 2 s before it asks after a task.
        .set("FAKE_CLAUDE_POLL_DEFAULT_MS", hub::Timers::FOR_TESTS.wait_poll.as_millis().to_string())
        // So a test waits out only the time limits it's about. The hub passes the workers' on to them.
        .set(timers, short)
        // Only a test about a background watcher turns it on, so unrelated pollers don't race the test.
        .set(watchers, none)
        .set(worker_timers, worker_short);
    super::ports::off_the_internet(&mut environment);
    environment
}

/// Gives workers a shutdown grace so much longer than [`TIMEOUT`] that a hub that gets through it within a test's wait
/// can't have sat through it.
pub(crate) fn patient_with_workers() -> Timers {
    Timers { shutdown_grace: Duration::from_mins(10), ..Timers::FOR_TESTS }
}

pub(crate) fn wait_until(what: &str, condition: impl FnMut() -> bool) {
    wait_while_progressing(what, || (), condition);
}

/// Gives up once `progress` has stayed the same for `TIMEOUT`, so it fails when the work stops, not when it's slow.
pub(crate) fn wait_while_progressing<P: PartialEq>(
    what: &str,
    mut progress: impl FnMut() -> P,
    mut condition: impl FnMut() -> bool,
) {
    let mut last = progress();
    loop {
        let held = waiting::thread::wait_ok(|| {
            if condition() {
                return Ok(true);
            }
            let now = progress();
            if now == last {
                return Err(format!("timed out waiting for {what}"));
            }
            last = now;
            Ok(false)
        });
        if held {
            return;
        }
    }
}

pub(crate) fn prompt_and_wait(client: &Connection, chat: &ChatId, text: &str) -> Seq {
    let sent = client.chat_prompt(chat, text, None).unwrap();
    wait_until("the reply to the prompt", || {
        test_hub::chat_meta(client, chat).reading.reply_seq > sent
            && test_hub::listed_chat(client, chat).activity.status == ChatStatus::Idle
    });
    sent
}

pub(crate) fn wait_for_background(client: &Connection, chat: &ChatId) {
    wait_until("the turn to leave tasks in the background", || {
        let activity = test_hub::listed_chat(client, chat).activity;
        activity.status == ChatStatus::Idle && activity.has_tasks
    });
}

pub(crate) fn wait_for_status(client: &Connection, chat: &ChatId, status: &ChatStatus) {
    wait_until(&format!("the chat to be {status:?}"), || {
        &test_hub::listed_chat(client, chat).activity.status == status
    });
}

pub(crate) fn related_records(client: &Connection, chat: &ChatId) -> protocol::client::related_records::Snapshot {
    client
        .snapshot(|api: protocol::client::transcripts::TranscriptsClient| api.related(chat.clone()).snapshot())
        .unwrap()
}

impl TestDaemon {
    pub(crate) fn events(&self, chat: &ChatId) -> Vec<ChatEvent> {
        hub::store::Store::recorded_events(&self.paths().database, chat).unwrap()
    }

    pub(crate) fn wait_for_turn_end(&self, client: &Connection, chat_id: &ChatId, count: usize) -> Vec<ChatEvent> {
        self.wait_for_turn_end_while_progressing(client, chat_id, count, || ())
    }

    pub(crate) fn wait_for_turn_end_while_progressing<P: PartialEq>(
        &self,
        client: &Connection,
        chat_id: &ChatId,
        count: usize,
        progress: impl FnMut() -> P,
    ) -> Vec<ChatEvent> {
        let mut events = Vec::new();
        wait_while_progressing(&format!("{count} turn(s) to end"), progress, || {
            events = self.events(chat_id);
            let ended = events.iter().filter(|e| matches!(e.body, EventBody::TurnEnded { .. })).count();
            ended >= count && test_hub::listed_chat(client, chat_id).activity.status == ChatStatus::Idle
        });
        events
    }
}

pub(crate) fn started_pid(events: &[ChatEvent]) -> Option<u32> {
    events.iter().find_map(|e| match &e.body {
        EventBody::AgentStarted { pid, .. } => Some(*pid),
        _ => None,
    })
}

#[cfg(unix)]
pub(crate) fn latest_started_pid(events: &[ChatEvent]) -> Option<u32> {
    events.iter().rev().find_map(|e| match &e.body {
        EventBody::AgentStarted { pid, .. } => Some(*pid),
        _ => None,
    })
}

pub(crate) fn assert_gapless(events: &[ChatEvent]) {
    for (i, event) in events.iter().enumerate() {
        assert_eq!(event.seq.get(), i as u64 + 1, "gap or duplicate at index {i}");
    }
}

pub(crate) fn assistant_text(events: &[ChatEvent]) -> String {
    let mut text = String::new();
    for event in events {
        if let EventBody::Assistant { blocks, .. } = &event.body {
            for block in blocks {
                if let ContentBlock::Text { text: t, .. } = block {
                    text.push_str(t);
                }
            }
        }
    }
    text
}

pub(crate) fn commit_settings(daemon: &TestDaemon, toml: &str) {
    let dir = daemon.repo().join(".conductor");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.toml"), toml).unwrap();
    git(&daemon.repo(), &["add", "."]);
    git(&daemon.repo(), &["commit", "-qm", "settings"]);
}

pub(crate) fn workspace(client: &Connection, id: &WorkspaceId) -> protocol::client::chat_lists::WorkspaceRow {
    test_hub::listed_workspaces(client).get(id).unwrap().clone()
}

/// Returns once the hub has looked for the workspace's pull request and recorded what it found, as a client sees it.
/// The hub looks in the background, as a turn ends or a push is seen. It returns at once if the pull request was looked
/// for before, so it waits only for the first look.
pub(crate) fn wait_for_pull_request_looked_for(client: &Connection, id: &WorkspaceId) {
    wait_until("the workspace's pull request to be looked for", || workspace(client, id).pull_request_link.is_some());
}

pub(crate) fn wait_for_setup(client: &Connection, id: &WorkspaceId) -> protocol::model::SetupStatus {
    let mut status = protocol::model::SetupStatus::Running;
    wait_until("setup to finish", || {
        status = workspace(client, id).setup;
        !matches!(status, protocol::model::SetupStatus::Running | protocol::model::SetupStatus::NotStarted)
    });
    status
}
