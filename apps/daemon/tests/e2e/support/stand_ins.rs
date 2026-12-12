use std::path::Path;

use super::TestDaemon;

pub(super) fn fake_agent() -> &'static Path {
    Path::new(env!("CARGO_BIN_FILE_FAKE_CLAUDE_fake_claude"))
}

pub(crate) fn daemon() -> &'static Path {
    Path::new(env!("CARGO_BIN_FILE_DAEMON_FOR_TESTS_daemon_for_tests"))
}

/// Only Unix had a worker that listened on a socket.
#[cfg(unix)]
pub(crate) fn earlier_worker() -> &'static Path {
    Path::new(env!("CARGO_BIN_FILE_DAEMON_FOR_TESTS_earlier_worker"))
}

pub(crate) fn misbehaving_worker() -> &'static Path {
    Path::new(env!("CARGO_BIN_FILE_MISBEHAVING_WORKER_misbehaving_worker"))
}

fn recording_provider() -> &'static Path {
    Path::new(env!("CARGO_BIN_FILE_RECORDING_PROVIDER_recording_provider"))
}

impl TestDaemon {
    /// Starts the hub again, since it reads its providers as it starts.
    pub(crate) fn make_through_a_provider(&mut self) {
        self.write_provider("workspaces", "home/clones", &[], &serde_json::json!([]));
    }

    /// `workers` are the builds of the worker for other machines.
    pub(crate) fn make_through_a_provider_given(&mut self, workers: &serde_json::Value) {
        self.write_provider("workspaces", "home/clones", &[], workers);
    }

    /// Its clones are kept apart from the hub's own `home/clones`, so a test shows it never reads the hub's disk.
    pub(crate) fn make_through_separate_provider(&mut self) {
        self.write_provider("workspaces", "provider-clones", &["--separate"], &serde_json::json!([]));
    }

    /// It says each workspace has its own machine, so its worktrees are kept apart from the hub's worktrees too.
    pub(crate) fn make_through_ephemeral_provider(&mut self) {
        let ephemeral = ["--separate", "--ephemeral", "--per-workspace"];
        self.write_provider("provider-workspaces", "provider-clones", &ephemeral, &serde_json::json!([]));
    }

    fn write_provider(&mut self, workspaces: &str, clones: &str, extra: &[&str], workers: &serde_json::Value) {
        self.kill_hub();
        let path = |name: &str| self.path(name).to_str().unwrap().to_string();
        let mut args = vec![
            "--worker".into(),
            daemon().to_str().unwrap().into(),
            "--instances".into(),
            path("provider-instances"),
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
        let provider = serde_json::json!({"name": "recording", "program": recording_provider(), "args": args});
        let file = serde_json::json!({"default": "recording", "providers": [provider], "workers": workers});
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
