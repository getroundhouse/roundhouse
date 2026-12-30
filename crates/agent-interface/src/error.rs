use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode, error_chain};
use protocol::paths::ENV_CLAUDE_BIN;

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("this worker doesn't know that kind of agent")]
    UnknownKind,
    #[error("could not find the `claude` CLI. Install it, or set {ENV_CLAUDE_BIN} to its path")]
    NotInstalled,
    #[error("couldn't install {agent} {version} on the worker")]
    Install { agent: &'static str, version: String, source: io::Error },
    #[error("could not start {bin} in {cwd}")]
    Start { bin: String, cwd: String, source: io::Error },
    #[error("{bin} started without its pipes")]
    NoPipes { bin: String },
    #[error("the agent has exited")]
    Exited,
    #[error("the agent didn't answer")]
    NoAnswer,
    /// The agent understood the request and said no, in its own words.
    #[error("{0}")]
    Refused(String),
    /// The agent took nothing, so the prompt can go once the turn ends.
    #[error("the agent won't take a prompt while its turn runs")]
    AfterTheTurn,
    /// The agent took the request and failed on it, or answered it with nothing, so what it did is unknown.
    #[error("{0}")]
    Failed(String),
    /// The agent doesn't know the request, such as one a newer CLI added, so asking again is pointless.
    #[error("{0}")]
    UnknownRequest(String),
    /// Refused rather than running at a level nobody chose.
    #[error(
        "this build has no name for that effort, so the agent can't use it. Update Roundhouse, or choose another level"
    )]
    UnknownEffort,
    /// The hub refuses a mode the agent doesn't offer before it gets here.
    #[error("this build has no name for that approval mode, so the agent can't use it")]
    UnknownMode,
    /// The agent said yes to a level of effort, then reported using `applied` instead, or said nothing of one.
    #[error("the agent kept its effort at {}, rather than {asked}", applied.as_deref().unwrap_or("what it was"))]
    NotApplied { asked: String, applied: Option<String> },
    /// A chat keeps what it was first told until it's compacted, so it doesn't start without them.
    #[error("couldn't write the agent's instructions to {}", path.display())]
    Instructions { path: PathBuf, source: io::Error },
    #[error("couldn't write to the agent")]
    Write(#[from] io::Error),
    #[error("couldn't encode a message for the agent")]
    Encode(#[from] serde_json::Error),
    #[error("the CLI gave no title")]
    NoTitle(#[from] NoTitle),
    #[error("the CLI didn't say whose account it's logged in to")]
    NoAccount(#[from] NoAccount),
    #[error("a one-off call to the CLI failed")]
    Call(#[from] CallFailed),
}

#[derive(Debug, thiserror::Error)]
pub enum NoAccount {
    #[error(transparent)]
    Call(#[from] CallFailed),
    #[error("it didn't say whether anyone is logged in")]
    Unreadable,
    /// The CLI's own settings can put something before the login it was given, such as an `env` that sets an API key.
    #[error("it runs under `{under}` rather than the login it was given, which its settings must put first")]
    Outranked { under: String },
}

#[derive(Debug, thiserror::Error)]
pub enum CallFailed {
    #[error("couldn't talk to it")]
    Io(#[source] io::Error),
    #[error("it didn't answer in {} s", .0.as_secs())]
    TimedOut(Duration),
}

#[derive(Debug, thiserror::Error)]
pub enum NoTitle {
    #[error("couldn't make an empty directory to run it in")]
    NoRoom(#[source] io::Error),
    #[error(transparent)]
    Call(#[from] CallFailed),
    /// `said` is the `result` of its `result` line if it had one, or else its stderr.
    #[error("it exited with {status}: {said}")]
    Failed { status: ExitStatus, said: String },
    #[error("it printed no result")]
    NoResult,
    #[error("it reported {0}")]
    Reported(String),
    #[error("it answered with nothing")]
    Empty,
    /// Nothing answers a question or an approval while it makes a title.
    #[error("it asked something rather than giving a title")]
    Asked,
}

impl From<AgentError> for ApiError {
    fn from(error: AgentError) -> Self {
        ApiError::new(ErrorCode::Worker, error_chain(&error))
    }
}
