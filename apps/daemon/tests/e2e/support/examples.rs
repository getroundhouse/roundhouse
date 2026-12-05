use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::Stack;

pub(super) fn fake_agent() -> &'static Path {
    static FAKE: OnceLock<PathBuf> = OnceLock::new();
    FAKE.get_or_init(|| example("fake_claude"))
}

pub(crate) fn daemon() -> &'static Path {
    static DAEMON: OnceLock<PathBuf> = OnceLock::new();
    DAEMON.get_or_init(|| example("daemon_for_tests"))
}

/// Only Unix had a worker that listened on a socket.
#[cfg(unix)]
pub(crate) fn earlier_worker() -> &'static Path {
    static EARLIER: OnceLock<PathBuf> = OnceLock::new();
    EARLIER.get_or_init(|| example("earlier_worker"))
}

pub(crate) fn misbehaving_worker() -> &'static Path {
    static MISBEHAVING: OnceLock<PathBuf> = OnceLock::new();
    MISBEHAVING.get_or_init(|| example("misbehaving_worker"))
}

fn recording_adapter() -> &'static Path {
    static ADAPTER: OnceLock<PathBuf> = OnceLock::new();
    ADAPTER.get_or_init(|| example("recording_adapter"))
}

fn example(name: &'static str) -> PathBuf {
    process::testing::Example::new(name).path()
}

impl Stack {
    /// Starts the hub again, since it reads its providers as it starts.
    pub(crate) fn make_through_an_adapter(&mut self) {
        self.write_adapter("workspaces", "home/clones", &[], &serde_json::json!([]));
    }

    /// `workers` are the builds of the worker for other machines.
    pub(crate) fn make_through_an_adapter_given(&mut self, workers: &serde_json::Value) {
        self.write_adapter("workspaces", "home/clones", &[], workers);
    }

    /// Its clones are kept apart from the hub's own `home/clones`, so a test shows it never reads the hub's disk.
    pub(crate) fn make_through_separate_adapter(&mut self) {
        self.write_adapter("workspaces", "adapter-clones", &["--separate"], &serde_json::json!([]));
    }

    /// It says each workspace has its own machine, so its worktrees are kept apart from the hub's worktrees too.
    pub(crate) fn make_through_ephemeral_adapter(&mut self) {
        let ephemeral = ["--separate", "--ephemeral", "--per-workspace"];
        self.write_adapter("adapter-workspaces", "adapter-clones", &ephemeral, &serde_json::json!([]));
    }

    fn write_adapter(&mut self, workspaces: &str, clones: &str, extra: &[&str], workers: &serde_json::Value) {
        self.kill_hub();
        let path = |name: &str| self.path(name).to_str().unwrap().to_string();
        let mut args = vec![
            "--worker".into(),
            daemon().to_str().unwrap().into(),
            "--instances".into(),
            path("adapter-instances"),
            "--workspaces-root".into(),
            path(workspaces),
            "--clones".into(),
            path(clones),
            "--made".into(),
            path("instances-made"),
            "--tickets".into(),
            path("tickets-given"),
        ];
        args.extend(extra.iter().map(|flag| (*flag).to_string()));
        let adapter = serde_json::json!({"name": "recording", "program": recording_adapter(), "args": args});
        let file = serde_json::json!({"default": "recording", "providers": [adapter], "workers": workers});
        std::fs::write(self.path("home/providers.json"), file.to_string()).unwrap();
        self.start_hub();
    }

    pub(crate) fn instances_made(&self) -> Vec<String> {
        self.lines_of("instances-made")
    }

    pub(crate) fn tickets_given(&self) -> Vec<(String, String)> {
        let given = self.lines_of("tickets-given");
        given.iter().map(|line| line.split_once(' ').unwrap()).map(|(id, t)| (id.into(), t.into())).collect()
    }

    pub(crate) fn workers_started(&self) -> Vec<protocol::provider::WorkerBuilds> {
        self.lines_of("instances-made.started").iter().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    fn lines_of(&self, name: &str) -> Vec<String> {
        let written = std::fs::read_to_string(self.path(name)).unwrap_or_default();
        written.lines().map(str::to_string).collect()
    }
}
