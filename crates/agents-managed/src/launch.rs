use std::path::{Path, PathBuf};
use std::time::Instant;

use agents::{AgentError, AgentOptions, BinaryLookup};
use process::Environment;
use protocol::model::{AgentKind, CliSource};
use protocol::worker::CLI_PREPARATION;
use tokio::sync::OnceCell;

use super::cache::{self, Installed};
use super::release::Release;

/// All requests on this worker, including one-off calls, share an installation. A failed request can retry.
pub struct AgentClis {
    cache: Option<PathBuf>,
    claude: Cli,
    codex: Cli,
    antigravity: Cli,
    image_prepared: OnceCell<()>,
}

enum Cli {
    Given(PathBuf),
    Managed(OnceCell<Installed>),
}

impl From<Option<PathBuf>> for Cli {
    fn from(path: Option<PathBuf>) -> Self {
        path.map_or_else(|| Self::Managed(OnceCell::new()), Self::Given)
    }
}

impl AgentClis {
    /// The Mac CI job fills this cache before timing tests. A test run alone can fill it on demand.
    #[cfg(any(test, feature = "testing"))]
    pub fn for_tests() -> Self {
        let cache = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/agent-clis");
        Self::new(Some(cache), None, None, None)
    }

    pub fn new(
        cache: Option<PathBuf>,
        claude: Option<PathBuf>,
        codex: Option<PathBuf>,
        antigravity: Option<PathBuf>,
    ) -> Self {
        Self {
            cache,
            claude: claude.into(),
            codex: codex.into(),
            antigravity: antigravity.into(),
            image_prepared: OnceCell::new(),
        }
    }

    /// A worker prepares one image, one repository at a time. Try each publisher once for the whole image.
    /// Only the first repository reports warnings. A workspace made from the image can retry on demand.
    pub async fn prepare_image(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        self.image_prepared
            .get_or_init(|| async {
                let [claude, codex, antigravity] = AgentKind::ALL.map(|agent| self.prepare(agent));
                let (claude, codex, antigravity) = tokio::join!(claude, codex, antigravity);
                for result in [claude, codex, antigravity] {
                    if let Err(error) = result {
                        warnings.push(protocol::client::error_chain(&error));
                    }
                }
            })
            .await;
        warnings
    }

    pub fn managed_version(agent: AgentKind) -> Option<String> {
        Release::pinned(agent).ok().map(|release| release.version)
    }

    pub async fn prepare_selected(
        &self,
        agent: AgentKind,
        source: CliSource,
        environment: &Environment,
    ) -> Result<AgentCli, AgentError> {
        match source {
            CliSource::Managed => return self.prepare(agent).await,
            CliSource::Unknown => return Err(AgentError::Refused("Unknown CLI source.".into())),
            CliSource::System => {}
        }
        if agent == AgentKind::Unknown {
            return Err(AgentError::UnknownKind);
        }
        let name = agent.executable();
        let path = environment.find_program(name).ok_or_else(|| {
            AgentError::Failed(format!("{name} wasn’t found. Install it or choose Managed in Agent installations."))
        })?;
        Ok(AgentCli { path, managed: None })
    }

    pub async fn prepare(&self, agent: AgentKind) -> Result<AgentCli, AgentError> {
        let cli = match agent {
            AgentKind::Claude => &self.claude,
            AgentKind::Codex => &self.codex,
            AgentKind::Antigravity => &self.antigravity,
            AgentKind::Unknown => return Err(AgentError::UnknownKind),
        };
        match cli {
            Cli::Given(path) => Ok(AgentCli { path: path.clone(), managed: None }),
            Cli::Managed(cell) => {
                let deadline = Instant::now() + CLI_PREPARATION;
                let preparing = cell.get_or_try_init(|| self.install(agent, deadline));
                let installed = tokio::time::timeout(CLI_PREPARATION, preparing)
                    .await
                    .map_err(|_| AgentError::Failed(format!("timed out preparing the {} CLI", agent.as_str())))??;
                Ok(AgentCli { path: installed.program.clone(), managed: Some(agent) })
            }
        }
    }

    async fn install(&self, agent: AgentKind, deadline: Instant) -> Result<Installed, AgentError> {
        let name = agent.as_str();
        let cache =
            self.cache.clone().filter(|path| path.is_absolute()).ok_or_else(|| {
                AgentError::Failed(format!("couldn't find this user's cache folder to install {name}"))
            })?;
        tokio::task::spawn_blocking(move || {
            let release = Release::pinned(agent)
                .map_err(|e| AgentError::Failed(format!("couldn't read the {name} release: {e}")))?;
            cache::install(&cache, agent, &release, deadline).map_err(|source| AgentError::Install {
                agent: name,
                version: release.version,
                source,
            })
        })
        .await
        .map_err(|e| AgentError::Failed(format!("installing {name} stopped: {e}")))?
    }
}

#[derive(Clone)]
pub struct AgentCli {
    path: PathBuf,
    managed: Option<AgentKind>,
}

impl AgentCli {
    /// Pinned release version when this executable came from Roundhouse's managed installs.
    #[must_use]
    pub fn managed_version(&self) -> Option<String> {
        self.managed.and_then(AgentClis::managed_version)
    }

    /// Only the executable belongs to Roundhouse. The agent still uses the machine's home and account.
    pub fn options(self, home: Option<&Path>, environment: Environment) -> AgentOptions {
        let environment = match self.managed {
            Some(AgentKind::Claude) => environment.with("DISABLE_AUTOUPDATER", "1"),
            Some(AgentKind::Antigravity) => environment.with("AGY_CLI_DISABLE_AUTO_UPDATE", "true"),
            Some(AgentKind::Codex | AgentKind::Unknown) | None => environment,
        };
        let binary = BinaryLookup { explicit: Some(self.path), path: None, home: home.map(Path::to_owned) };
        AgentOptions { binary, environment, ..Default::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_programs_keep_the_machine_home_and_disable_their_own_updaters() {
        let home = tempfile::tempdir().unwrap();
        for (agent, flag, value) in [
            (AgentKind::Claude, "DISABLE_AUTOUPDATER", "1"),
            (AgentKind::Antigravity, "AGY_CLI_DISABLE_AUTO_UPDATE", "true"),
        ] {
            let program = home.path().join("cached");
            let cli = AgentCli { path: program.clone(), managed: Some(agent) };
            let environment = Environment::NONE.with("OTHER", "kept").with(flag, "0");
            let options = cli.options(Some(home.path()), environment);
            assert_eq!(options.binary.explicit, Some(program));
            assert_eq!(options.binary.home.as_deref(), Some(home.path()));
            assert_eq!(options.environment.var(flag).unwrap(), value);
            assert_eq!(options.environment.var("OTHER").unwrap(), "kept");
        }
    }
}
