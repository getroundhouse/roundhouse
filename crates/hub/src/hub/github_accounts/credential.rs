use std::sync::Arc;
use std::sync::atomic::Ordering;

use protocol::client::HubNotice;
use protocol::model::ProviderName;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tracing::warn;

use super::super::Hub;
use super::super::wall_clock::check_by_the_wall_clock;
use crate::github_logins::DefaultCredential;
use crate::hub::{GithubAppBot, GithubAppSaid, GithubProfile, GithubUsername, InstalledOn};

impl Hub {
    pub(crate) fn leaves_github_to_machine(&self, name: &ProviderName) -> bool {
        if name.is_local() {
            return !self.local_project_github.load(Ordering::Relaxed);
        }
        self.providers().leaves_github_to_machine(name)
    }

    pub(crate) async fn worker_credential(
        &self,
        id: protocol::model::WorkspaceId,
        managed: bool,
        reconnect: bool,
    ) -> Result<watch::Receiver<protocol::worker::GithubCredential>, protocol::client::ApiError> {
        let logins = self.github_logins.clone();
        let clock = self.clock().clone();
        super::super::off_thread(move || logins.follow_worker(id, managed, reconnect, clock.now_ms())).await
    }

    pub(crate) fn project_credentials(&self) -> watch::Receiver<crate::github_logins::ProjectCredentials> {
        self.github_logins.project_credentials()
    }

    pub(crate) fn project_credential(&self, project: &protocol::model::ProjectId) -> DefaultCredential {
        self.project_credentials().borrow().for_project(project).clone()
    }

    pub(crate) fn git_credential(&self) -> watch::Receiver<DefaultCredential> {
        self.github_logins.git_credential()
    }

    /// The hub calls it before it serves any client, so no client misses a change made after the records it lists. It's
    /// followed here rather than told of by each change, since each change to the logins has the logins record it.
    pub(crate) fn tell_of_what_workers_are_sent(self: &Arc<Self>) -> impl Future<Output = ()> + Send + 'static {
        let (hub, mut recorded) = (Arc::clone(self), self.github_logins.recorded_settings());
        async move {
            while recorded.changed().await.is_ok() {
                let settings = recorded.borrow_and_update().clone();
                if let Some(settings) = settings {
                    hub.notify(HubNotice::HubSettings(settings));
                }
            }
        }
    }

    pub(crate) async fn watch_github_logins(self: Arc<Self>) {
        // Each is read again each day while the checks run, so what's read of it meanwhile is current.
        self.observations_kept_current::<GithubUsername>().await;
        self.observations_kept_current::<GithubProfile>().await;
        self.observations_kept_current::<GithubAppSaid>().await;
        self.observations_kept_current::<GithubAppBot>().await;
        self.observations_kept_current::<InstalledOn>().await;
        let stopped = stopped(self.github_checks_stopped.subscribe());
        let clock = self.clock().clone();
        check_by_the_wall_clock(
            self.timers.check_github_logins_every,
            move || clock.now_ms(),
            stopped,
            |now_ms| {
                let hub = Arc::clone(&self);
                async move { hub.check_github_logins(now_ms).await }
            },
        )
        .await;
        self.observations_no_longer_kept::<GithubUsername>().await;
        self.observations_no_longer_kept::<GithubProfile>().await;
        self.observations_no_longer_kept::<GithubAppSaid>().await;
        self.observations_no_longer_kept::<GithubAppBot>().await;
        self.observations_no_longer_kept::<InstalledOn>().await;
    }

    /// A check under way that has started its renewals ends once they have, since GitHub revokes what a renewal renews
    /// as it gives the next, so dropping what it gave would have the account need signing in again. That makes a stop
    /// at most about 15 s longer. Making a token and looking for an app's installations are dropped where they are.
    pub(crate) async fn stop_checking_github_logins(&self, watching: JoinHandle<()>) {
        self.github_checks_stopped.send_replace(true);
        if let Err(e) = watching.await {
            warn!(name: "github.logins_unchecked", error = %e, "Couldn't check the GitHub logins as the hub stopped");
        }
    }
}

pub(super) async fn stopped(mut checks_stopped: watch::Receiver<bool>) {
    // An error says the hub has gone, which stops the checks too.
    let _gone = checks_stopped.wait_for(|stopped| *stopped).await;
}
