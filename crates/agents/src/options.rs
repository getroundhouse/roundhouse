use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use process::Environment;
use protocol::model::{AgentLogin, LoginToken};
use tokio::sync::{mpsc, oneshot, watch};

/// The worker adds the run before asking its hub to check or replace access.
#[derive(Debug)]
pub struct RenewLogin {
    pub attempt: u32,
    pub previous: LoginToken,
    pub can_reuse: bool,
    pub reply: oneshot::Sender<Result<protocol::worker::RenewedLogin, protocol::event::diagnostic::LoginError>>,
}

use crate::ToolServers;

#[derive(Clone, Debug, Default)]
pub struct BinaryLookup {
    /// Used as given, without looking anywhere else.
    pub explicit: Option<PathBuf>,
    pub path: Option<OsString>,
    /// For the places the installers use under it.
    pub home: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct AgentOptions {
    pub binary: BinaryLookup,
    /// Where the process's pid is written, so something can stop it if this worker is killed. Removed when the process
    /// exits.
    pub pid_file: Option<PathBuf>,
    /// `None` for a one-off call, and for an agent that goes without them.
    pub tools: Option<ToolServers>,
    pub questions: crate::ChatQuestions,
    /// `None` for a one-off call, which has its own system prompt.
    pub instructions: Option<Instructions>,
    /// `None` runs it under this machine's own login.
    pub login: Option<AgentLogin>,
    pub renewal: Option<mpsc::Sender<RenewLogin>>,
    /// Goes on the CLI last as it starts.
    pub environment: Environment,
    /// The part of `environment` that the agent's commands must have too, which a CLI that filters what its commands
    /// inherit, as Codex can, gives them anyway. Empty where nothing is required.
    pub required_environment: Vec<(String, String)>,
    pub drain_grace: DrainGrace,
    /// Set as [`AgentProcess::is_gone`](crate::AgentProcess::is_gone) turns true, which can be before the start has
    /// returned. It says nothing of whether the output has all been read. Two runs can't share one.
    pub gone: watch::Sender<bool>,
}

/// How long an exited CLI's stdout and stderr are read, both at once, before its run ends without the rest, since
/// something it started can hold them open for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrainGrace(pub Duration);

impl DrainGrace {
    /// Long enough for what the CLI printed as it exited to be read.
    pub const DEFAULT: Self = Self(Duration::from_secs(5));
}

impl Default for DrainGrace {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Clone, Debug)]
pub struct Instructions {
    pub text: String,
    /// For a CLI that reads them from a file, as Claude's does, which keeps them off its command line, where they'd
    /// fill every listing of its processes. Out of the worktree, where the agent and git would see it.
    pub file: PathBuf,
}
