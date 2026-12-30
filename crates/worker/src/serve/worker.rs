use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agents::{AgentError, AgentOptions, DrainGrace};
use agents_managed::AgentCli;
use process::Environment;
use protocol::Build;
use protocol::model::{AgentKind, CliSource};
use protocol::paths::AGENTS_DIR;
use tokio::sync::watch;

use super::moves::Moves;
use super::usage::RunningAgents;
use super::v8::{Archive, HubLinkV8, SetupRuns};
use super::worktrees::Watches;
use crate::aws::{AwsCredentialHelper, AwsEnvironment};
use crate::deleting::Deleter;
use crate::git::{self, ChangeSummaries, Clones};
use crate::git_environment::{CredentialHelper, GitEnvironment, required_environment};
use crate::terminals::Terminals;
use crate::tools::{ComputerHelper, Computers, HubCalls, Tools};

pub struct Config {
    pub build: Build,
    pub metrics: Option<Arc<crate::Metrics>>,
    pub workspaces_root: PathBuf,
    pub state_dir: PathBuf,
    /// Shared by every worker its provider runs on the machine, and outlives any instance.
    pub clones_dir: PathBuf,
    pub home: Option<PathBuf>,
    pub clis: agents_managed::AgentClis,
    /// Where one-off agent calls run, each in a new empty directory, with no project's instructions above it.
    pub scratch_dir: PathBuf,
    pub deleter: Deleter,
    pub credential_helper: CredentialHelper,
    pub aws_credential_helper: AwsCredentialHelper,
    /// The worker executable starts a terminal's shell on its PTY on Unix so the worker doesn't fork.
    /// See `process::OnPty`. Windows doesn't run it.
    pub pty_starter: PathBuf,
    /// What runs each chat's helper for using apps.
    pub computer_helper: ComputerHelper,
    /// What every process the worker starts is given beyond the worker's own environment, before the hub's git
    /// credential: `Environment::NONE` in the product, and a test's whole environment in a test. The worker takes
    /// git's repository variables out of it, as `git::in_no_repository` says.
    pub machine: Environment,
    pub timers: crate::Timers,
}

impl Config {
    pub(super) async fn prepare_cli(&self, agent: AgentKind, source: CliSource) -> Result<AgentCli, AgentError> {
        self.clis.prepare_selected(agent, source, &self.machine).await
    }

    #[cfg(any(test, feature = "testing"))]
    /// A worker of the workspace in `dir`, on a machine with none of the agents' CLIs. Nothing it runs deletes a
    /// worktree, asks git for a credential, opens a terminal or uses an app until a test names a program for it.
    pub fn for_test(dir: &std::path::Path, machine: Environment) -> Self {
        let none = || process::Program::new("not-in-this-test", std::iter::empty::<&str>());
        Self {
            build: Build::UNSTAMPED,
            metrics: None,
            workspaces_root: dir.join("ws"),
            state_dir: dir.join("state"),
            clones_dir: dir.join("clones"),
            home: None,
            clis: agents_managed::AgentClis::new(None, None, None, None),
            scratch_dir: dir.to_path_buf(),
            deleter: Deleter(none()),
            credential_helper: CredentialHelper(none()),
            aws_credential_helper: AwsCredentialHelper(none()),
            pty_starter: "not-in-this-test".into(),
            computer_helper: ComputerHelper(none()),
            machine,
            timers: crate::Timers::DEFAULT,
        }
    }
}

/// What the worker keeps between connections, for all it serves.
pub(super) struct State {
    pub(super) config: Config,
    /// Serializes every patch the worker applies, so two saves of one file can't both read it before either writes.
    /// One for all files, since a patch is quick: finding a hunk takes a step for each place its rarest line is, after
    /// steps linear in the file's length, bounded by the limit on a whole file read.
    pub(super) patch_lock: tokio::sync::Mutex<()>,
    pub(super) setup: SetupRuns,
    pub(super) archive: Archive,
    pub(super) stopping: watch::Sender<bool>,
    calls: AtomicU64,
    pub(super) moves: Moves,
    pub(super) watches: Watches,
    pub(super) agents: RunningAgents,
    pub(super) tools: Arc<Tools>,
    pub(super) git_environment: Arc<GitEnvironment>,
    pub(super) aws: Arc<AwsEnvironment>,
    pub(super) clones: Clones,
    pub(super) changes: ChangeSummaries,
    pub(super) base_changed: watch::Sender<()>,
    pub(super) terminals: Terminals,
}

impl State {
    /// Removes the git and AWS settings that the instance's last worker left, if it was killed.
    pub(super) fn new(config: Config, hub: watch::Receiver<Option<HubLinkV8>>) -> Self {
        let git_environment = GitEnvironment::new(&config.state_dir, &config.credential_helper, config.machine.clone());
        git_environment.remove();
        git::start_lookup(git_environment.current());
        let hub = Arc::new(HubCalls::new(hub));
        let aws = AwsEnvironment::new(&config.state_dir, &config.aws_credential_helper, hub.clone());
        aws.remove();
        let records = config.state_dir.join(AGENTS_DIR);
        let computers = Computers::new(
            config.computer_helper.clone(),
            config.machine.clone(),
            records.clone(),
            computer::Limits::PRODUCT,
        );
        Self {
            patch_lock: tokio::sync::Mutex::new(()),
            setup: SetupRuns::default(),
            archive: Archive::default(),
            stopping: watch::Sender::new(false),
            calls: AtomicU64::new(0),
            moves: Moves::default(),
            watches: Watches::default(),
            terminals: Terminals::new(records, config.pty_starter.clone(), config.timers),
            agents: RunningAgents::default(),
            tools: Arc::new(Tools::new(hub, config.build, computers)),
            clones: Clones::new(config.clones_dir.clone()),
            changes: ChangeSummaries::default(),
            base_changed: watch::Sender::new(()),
            config,
            git_environment: Arc::new(git_environment),
            aws: Arc::new(aws),
        }
    }

    /// Each one-off call needs a separate record so the provider can stop it if this worker is killed.
    pub(super) fn call_pid_file(&self, what: &str) -> PathBuf {
        let call = self.calls.fetch_add(1, Ordering::Relaxed);
        self.config.state_dir.join(AGENTS_DIR).join(format!("{what}-{call}.pid"))
    }

    /// What the next process the worker starts is given. That's for git too, since its hooks and filters run a
    /// repository's own code.
    pub(super) fn given(&self) -> Arc<Environment> {
        self.gives()()
    }

    /// As [`given`](Self::given), for what goes on starting processes, such as a watch.
    pub(super) fn gives(&self) -> impl Fn() -> Arc<Environment> + Send + Sync + use<> {
        let (git, aws) = (self.git_environment.clone(), self.aws.clone());
        move || aws.over(git.current())
    }

    /// A chat, title or account read inherits the git credential and AWS access current at launch.
    pub(super) fn agent_options(&self, cli: AgentCli) -> AgentOptions {
        let given = self.given();
        AgentOptions {
            required_environment: required_environment(&given),
            drain_grace: DrainGrace(self.config.timers.agent_drain),
            ..cli.options(self.config.home.as_deref(), (*given).clone())
        }
    }
}
