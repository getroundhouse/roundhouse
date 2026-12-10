use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use process::Environment;
use protocol::model::{GithubToken, GithubUsername};
use serde::Deserialize;
use tokio::time::Instant;

use super::running::{Unran, run_gh};
use super::token::token;
use crate::machine_environment::MachineEnvironment;

/// Every run of `gh` for a read together, so a `gh` that hangs holds up only the read.
const READ_WITHIN: Duration = Duration::from_secs(15);

const TOKENS: [&str; 2] = ["GH_TOKEN", "GITHUB_TOKEN"];

/// `gh` 2.81 is the first to print this JSON, which it prints with a zero exit code however the login stands.
/// `--no-refresh`, since `gh` 2.103 would otherwise renew a token, rotating what renews it, so reading it can't change
/// it.
const ASKED: [&str; 8] = ["auth", "status", "--active", "--hostname", "github.com", "--json", "hosts", "--no-refresh"];

/// The arguments for a `gh` older than the one that has `--no-refresh`, which has nothing to renew.
const ASKED_OF_AN_OLDER_GH: [&str; 7] = ["auth", "status", "--active", "--hostname", "github.com", "--json", "hosts"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GhTokens {
    /// With `GH_TOKEN` and `GITHUB_TOKEN` as agents on the hub's machine have them, so what's read is who `gh` is to an
    /// agent there.
    AsAgentsHaveThem,
    /// With `GH_TOKEN` and `GITHUB_TOKEN` taken out, so what's read is the login `gh auth login` and `gh auth switch`
    /// change, whatever the hub was started with or the profile exports.
    TakenOut,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(any(test, feature = "testing")),
    expect(unreachable_pub, reason = "re-exported under the testing feature")
)]
pub enum GhRead {
    /// `token` is `None` where it printed none, and `renews` is whether `gh` renews it by itself.
    LoggedIn { username: GithubUsername, token: Option<GithubToken>, renews: bool },
    /// `gh` is there, and logged in to nothing for github.com.
    LoggedOut,
    /// There's no `gh` on the machine's `PATH`.
    NotInstalled,
}

#[derive(Debug, thiserror::Error)]
#[error("couldn't tell who gh is logged in to github.com as: {0}")]
pub(crate) struct GhUnread(String);

#[derive(Clone, Debug)]
#[cfg_attr(
    not(any(test, feature = "testing")),
    expect(unreachable_pub, reason = "re-exported under the testing feature")
)]
pub struct GhStandIn {
    pub taken_out: Result<GhRead, String>,
    pub as_agents: Result<GhRead, String>,
    pub renewed: Option<GithubToken>,
}

impl Default for GhStandIn {
    fn default() -> Self {
        Self { taken_out: Ok(GhRead::NotInstalled), as_agents: Ok(GhRead::NotInstalled), renewed: None }
    }
}

enum Backing {
    System {
        machine: MachineEnvironment,
        dir: PathBuf,
    },
    #[cfg_attr(not(any(test, feature = "testing")), expect(dead_code, reason = "constructed only in tests"))]
    StandIn(Arc<Mutex<GhStandIn>>),
}

/// Given what everything the hub starts there is, so it's found on that `PATH`.
pub(crate) struct Gh {
    backing: Backing,
}

impl Gh {
    /// Run in `dir`, the hub's data directory, so it's in no repository.
    pub(crate) fn new(machine: MachineEnvironment, dir: PathBuf) -> Self {
        Self { backing: Backing::System { machine, dir } }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn stand_in(stand_in: GhStandIn) -> Self {
        Self { backing: Backing::StandIn(Arc::new(Mutex::new(stand_in))) }
    }

    /// Refused when `gh` took too long, failed, as one older than 2.81 does, printed what the hub can't read, or named
    /// nobody, as for a token in the environment whose owner GitHub didn't say.
    pub(crate) async fn read(&self, tokens: GhTokens) -> Result<GhRead, GhUnread> {
        match &self.backing {
            Backing::System { machine, dir } => {
                let until = Instant::now() + READ_WITHIN;
                let given = given_from(machine, tokens);
                let Some(printed) = status(&given, dir, until).await? else { return Ok(GhRead::NotInstalled) };
                let Read::LoggedIn { username, refreshable } = parse(&printed.stdout)
                    .ok_or_else(|| GhUnread("gh printed something else, or named nobody".into()))?
                else {
                    return Ok(GhRead::LoggedOut);
                };
                let token = token(until.saturating_duration_since(Instant::now()), &given, dir, false).await;
                Ok(GhRead::LoggedIn { username: username.into(), token, renews: refreshable })
            }
            Backing::StandIn(stand_in) => {
                let state = stand_in.lock();
                let answer = match tokens {
                    GhTokens::TakenOut => &state.taken_out,
                    GhTokens::AsAgentsHaveThem => &state.as_agents,
                };
                answer.clone().map_err(GhUnread)
            }
        }
    }

    /// The token `gh` prints once it has renewed one it renews by itself whose time is up, as any run of `gh` the
    /// person makes would. `None` when it printed none.
    pub(crate) async fn renewed(&self, tokens: GhTokens) -> Option<GithubToken> {
        match &self.backing {
            Backing::System { machine, dir } => token(READ_WITHIN, &given_from(machine, tokens), dir, true).await,
            Backing::StandIn(stand_in) => stand_in.lock().renewed.clone(),
        }
    }

    /// The machine's environment, so a `gh` installed with Homebrew is found by a hub an app started.
    #[cfg(test)]
    pub(super) fn given(&self, tokens: GhTokens) -> Environment {
        match &self.backing {
            Backing::System { machine, .. } => given_from(machine, tokens),
            Backing::StandIn(_) => Environment::NONE,
        }
    }
}

fn given_from(machine: &MachineEnvironment, tokens: GhTokens) -> Environment {
    match tokens {
        GhTokens::AsAgentsHaveThem => machine.given(),
        GhTokens::TakenOut => TOKENS.into_iter().fold(machine.given(), Environment::without),
    }
}

/// `None` when there's no `gh`.
async fn status(given: &Environment, dir: &Path, until: Instant) -> Result<Option<Output>, GhUnread> {
    let run = |args: &'static [&'static str]| {
        let within = until.saturating_duration_since(Instant::now());
        async move { run_gh(within, given, dir, args).await }
    };
    let printed = match run(&ASKED).await {
        Ok(printed) if refused(&printed, "--no-refresh") => run(&ASKED_OF_AN_OLDER_GH).await,
        ran => ran,
    };
    let printed = match printed {
        Ok(printed) => printed,
        Err(Unran::Missing) => return Ok(None),
        Err(Unran::Failed(why)) => return Err(GhUnread(why)),
    };
    if !printed.status.success() {
        // Why, in the hub's words rather than what `gh` printed, which can name the person's own login.
        let why = if refused(&printed, "--json") {
            "gh is older than 2.81, the first to say".into()
        } else {
            exited(&printed)
        };
        return Err(GhUnread(why));
    }
    Ok(Some(printed))
}

fn refused(printed: &Output, flag: &str) -> bool {
    !printed.status.success() && String::from_utf8_lossy(&printed.stderr).contains(&format!("unknown flag: {flag}"))
}

/// What `gh auth status` prints, as far as it's read, so nothing else it prints, such as a token, is kept even while
/// it's read.
#[derive(Deserialize)]
struct Status {
    hosts: HashMap<String, Vec<Entry>>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    active: bool,
    /// Empty for a token from where it runs whose owner GitHub didn't say.
    #[serde(default)]
    login: String,
    /// `gh` 2.103 is the first to have and say it.
    #[serde(default)]
    refreshable: bool,
}

enum Read {
    LoggedIn { username: String, refreshable: bool },
    LoggedOut,
}

/// `None` when it isn't what `gh` prints, or names nobody for the login it uses.
fn parse(printed: &[u8]) -> Option<Read> {
    let status: Status = serde_json::from_slice(printed).ok()?;
    let Some(logins) = status.hosts.get("github.com").filter(|logins| !logins.is_empty()) else {
        return Some(Read::LoggedOut);
    };
    let used = logins.iter().find(|login| login.active)?;
    (!used.login.is_empty()).then(|| Read::LoggedIn { username: used.login.clone(), refreshable: used.refreshable })
}

fn exited(printed: &Output) -> String {
    match printed.status.code() {
        Some(code) => format!("gh failed with exit code {code}"),
        None => "gh was stopped".to_string(),
    }
}
