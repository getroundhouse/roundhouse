use std::path::Path;
use std::sync::Arc;

use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::worker::GithubCredential;
use tokio::sync::{OnceCell, watch};
use tracing::{debug, warn};

use super::files::{Files, Handed};
use super::git_version::reads_the_config;
use super::helper::CredentialHelper;
use super::settings;

const NEWER_HUB: &str = "This workspace's worker is older than Roundhouse's hub, and can't use the GitHub account it was \
                         given, so its agents push as nobody until the hub replaces the worker with its own build.";

/// What git and `gh` are given in every process the worker starts: the worker's git settings, and the git credential
/// its hub sets.
pub(crate) struct GitEnvironment {
    files: Arc<Files>,
    /// The worker's environment before its git settings, which a credential the hub sets builds on, since it replaces
    /// them.
    before_settings: Environment,
    without_credential: Arc<Environment>,
    current: watch::Sender<Arc<Environment>>,
    git: OnceCell<Result<(), String>>,
}

impl GitEnvironment {
    pub(crate) fn new(state_dir: &Path, helper: &CredentialHelper, machine: Environment) -> Self {
        let files = Arc::new(Files::new(state_dir, helper.0.words()));
        let before_settings = crate::git::in_no_repository(machine);
        let without_credential = Arc::new(settings::under_the_machines_login(before_settings.clone()));
        let current = watch::Sender::new(without_credential.clone());
        Self { files, before_settings, without_credential, current, git: OnceCell::new() }
    }

    /// Ignores the hub's credential, for what reads the machine's own login, such as who its `gh` is logged in as.
    pub(crate) fn without_credential(&self) -> &Environment {
        &self.without_credential
    }

    /// For the next process the worker starts.
    pub(crate) fn current(&self) -> Arc<Environment> {
        self.current.borrow().clone()
    }

    /// The environment given to processes, as it changes, for something that starts processes for a while, such as a
    /// watch.
    pub(crate) fn changes(&self) -> watch::Receiver<Arc<Environment>> {
        self.current.subscribe()
    }

    /// Every process started once this returns has it, and one started under one before reads it from its next `git`
    /// or `gh`. Refused as `Unavailable` where it can't be applied, as with a git older than 2.31, leaving the
    /// machine's login. One of a kind this worker doesn't know blocks pushing, and is refused as `Unsupported`.
    /// *Unconfirmed:* refusing one it blocked for.
    pub(crate) async fn set(&self, credential: GithubCredential) -> Result<(), ApiError> {
        debug!(name: "git_credential.set_started", "Applying the hub's git credential");
        // Only what changes git's config needs a git that reads it.
        let needs_no_git = Ok(());
        let git = if matches!(credential, GithubCredential::MachineLogin) {
            &needs_no_git
        } else {
            self.git.get_or_init(|| async { git_reads_the_config(&self.current()).await }).await
        };
        let applied = self.apply(credential, git).await;
        debug!(name: "git_credential.set_finished", applied = applied.is_ok(), "Finished applying the hub's git credential");
        applied
    }

    pub(super) async fn apply(&self, credential: GithubCredential, git: &Result<(), String>) -> Result<(), ApiError> {
        let unknown = matches!(credential, GithubCredential::Unknown);
        let handed = match credential {
            GithubCredential::MachineLogin => return self.leave_to_the_machine().await,
            GithubCredential::Account(credential) => Handed::Account(credential),
            GithubCredential::Blocked { reason } => Handed::Blocked(reason),
            GithubCredential::Unknown => Handed::Blocked(NEWER_HUB.to_string()),
        };
        if let Err(why) = git {
            self.leave_to_the_machine().await?;
            let why = format!("this worker can't hand on a git credential: {why}");
            return Err(ApiError::new(ErrorCode::Unavailable, why));
        }
        let files = self.files.clone();
        let written = tokio::task::spawn_blocking(move || files.write(&handed)).await.map_err(std::io::Error::other);
        if let Err(e) = written.and_then(|written| written) {
            self.leave_to_the_machine().await?;
            let why = format!("couldn't write the git credential's files: {e}");
            return Err(ApiError::new(ErrorCode::Unavailable, why));
        }
        self.current.send_replace(Arc::new(self.files.environment(&self.before_settings)));
        if unknown {
            return Err(ApiError::new(ErrorCode::Unsupported, "this worker doesn't know the kind of git credential"));
        }
        Ok(())
    }

    async fn leave_to_the_machine(&self) -> Result<(), ApiError> {
        self.current.send_replace(self.without_credential.clone());
        let files = self.files.clone();
        let removed = tokio::task::spawn_blocking(move || files.remove()).await.map_err(std::io::Error::other);
        removed.and_then(|removed| removed).map_err(|e| {
            ApiError::new(ErrorCode::Unavailable, format!("couldn't remove the git credential's files: {e}"))
        })
    }

    /// Called as the worker starts and as it exits, so no snapshot of the machine keeps a token. A killed worker's stay
    /// until the next starts on its instance, since the provider clears each run's files and not these. *Unconfirmed.*
    pub(crate) fn remove(&self) {
        self.current.send_replace(self.without_credential.clone());
        if let Err(e) = self.files.remove() {
            warn!(name: "git_credential.files_unremoved", error = %e, "Couldn't remove the git credential's files");
        }
    }
}

async fn git_reads_the_config(given: &Environment) -> Result<(), String> {
    debug!(name: "git_credential.version_started", "Asking git for its version");
    let said = crate::git::version(given).await;
    debug!(name: "git_credential.version_finished", succeeded = said.is_ok(), "Finished asking git for its version");
    reads_the_config(&said.map_err(|e| e.message)?)
}
