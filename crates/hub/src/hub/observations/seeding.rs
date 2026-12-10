use protocol::client::{ApiError, ObservationNotice};
use protocol::model::{GithubAccountId, Observation, ObservationKey, Observed, SessionId, WaitId, WorkspaceId};

use super::github_kinds::{
    GithubAppBot, GithubAppSaid, GithubProfile, GithubRepository, GithubUsername, InstalledOn, RepositoryReach,
    RepositoryUnlinked,
};
use super::hub_kinds::ReleaseOffered;
use super::kept::{Kept, Said};
use super::kinds::{
    AccountIdentity, AccountLimits, Kind, ModelCatalog, Referenced, SessionCache, SessionContext, SessionKey,
    SessionTodos, SessionToolServers, WaitKey, WaitRead, WorkspaceChanges, WorkspaceLines, WorkspacePullRequest,
    WorkspacePullRequestDetail, WorkspaceRepositoryUnseen,
};
use super::workspace_kinds::{WorkspaceBranches, WorkspaceWorkerBuild};
use crate::hub::Hub;
use crate::store::Store;

impl Hub {
    /// Writes a pre-built observation directly into the matching table under a real revision, preserving
    /// [`Observed::Current`] vs [`Observed::AsOf`]. When `notify` is true, broadcasts the update on the hub's feed.
    pub async fn seed_observation(&self, observation: Observation, notify: bool) -> Result<(), ApiError> {
        use Observation as O;
        match observation {
            O::WorkspaceLines { workspace_id, lines, .. } => {
                self.seed_one::<WorkspaceLines>(workspace_id, lines, notify).await
            }
            O::WorkspaceChanges { workspace_id, changes, .. } => {
                self.seed_one::<WorkspaceChanges>(workspace_id, changes, notify).await
            }
            O::WorkspacePullRequest { workspace_id, pull_request, .. } => {
                self.seed_one::<WorkspacePullRequest>(workspace_id, pull_request, notify).await
            }
            O::WorkspacePullRequestDetail { workspace_id, detail, .. } => {
                self.seed_one::<WorkspacePullRequestDetail>(workspace_id, detail, notify).await
            }
            O::WorkspaceRepositoryUnseen { workspace_id, unseen, .. } => {
                self.seed_one::<WorkspaceRepositoryUnseen>(workspace_id, unseen, notify).await
            }
            O::Reference { reference, said, .. } => self.seed_one::<Referenced>(reference, said, notify).await,
            O::WorkspaceBranches { workspace_id, branches, .. } => {
                self.seed_one::<WorkspaceBranches>(workspace_id, branches, notify).await
            }
            O::WorkspaceWorkerBuild { workspace_id, build, .. } => {
                self.seed_one::<WorkspaceWorkerBuild>(workspace_id, build, notify).await
            }
            O::RepositoryReach { repo, reach, .. } => self.seed_one::<RepositoryReach>(repo, reach, notify).await,
            O::GithubRepository { id, said, .. } => self.seed_one::<GithubRepository>(id, said, notify).await,
            O::RepositoryUnlinked { repo, why, .. } => self.seed_one::<RepositoryUnlinked>(repo, why, notify).await,
            O::GithubUsername { account, username, .. } => {
                self.seed_one::<GithubUsername>(account, username, notify).await
            }
            O::GithubAppSaid { app, said, .. } => self.seed_one::<GithubAppSaid>(app, said, notify).await,
            O::GithubAppBot { app, bot, .. } => self.seed_one::<GithubAppBot>(app, bot, notify).await,
            O::InstalledOn { account, on, .. } => self.seed_one::<InstalledOn>(account, on, notify).await,
            O::ModelCatalog { list, catalog, .. } => self.seed_one::<ModelCatalog>(list, catalog, notify).await,
            O::AccountIdentity { account, identity, .. } => {
                self.seed_one::<AccountIdentity>(account, identity, notify).await
            }
            O::AccountLimits { account, limits, .. } => self.seed_one::<AccountLimits>(account, limits, notify).await,
            O::SessionContext { session_id, context, .. } => {
                self.seed_one::<SessionContext>(self.session_key_for(session_id), context, notify).await
            }
            O::SessionTodos { session_id, todos, .. } => {
                self.seed_one::<SessionTodos>(self.session_key_for(session_id), todos, notify).await
            }
            O::SessionToolServers { session_id, servers, .. } => {
                self.seed_one::<SessionToolServers>(self.session_key_for(session_id), servers, notify).await
            }
            O::SessionCache { session_id, cache, .. } => {
                self.seed_one::<SessionCache>(self.session_key_for(session_id), cache, notify).await
            }
            O::WaitRead { session_id, wait, read, .. } => {
                self.seed_one::<WaitRead>(self.wait_key_for(session_id, wait), read, notify).await
            }
            O::ReleaseOffered { offered, .. } => self.seed_one::<ReleaseOffered>((), offered, notify).await,
            O::Unknown => Ok(()),
        }
    }

    /// Removes a seeded observation by key under a real revision, optionally broadcasting the removal on the hub's
    /// feed.
    pub async fn seed_observation_removed(&self, key: ObservationKey, notify: bool) -> Result<(), ApiError> {
        use ObservationKey as K;
        match key {
            K::WorkspaceLines { workspace_id } => self.drop_one::<WorkspaceLines>(workspace_id, notify).await,
            K::WorkspaceChanges { workspace_id } => self.drop_one::<WorkspaceChanges>(workspace_id, notify).await,
            K::WorkspacePullRequest { workspace_id } => {
                self.drop_one::<WorkspacePullRequest>(workspace_id, notify).await
            }
            K::WorkspacePullRequestDetail { workspace_id } => {
                self.drop_one::<WorkspacePullRequestDetail>(workspace_id, notify).await
            }
            K::WorkspaceRepositoryUnseen { workspace_id } => {
                self.drop_one::<WorkspaceRepositoryUnseen>(workspace_id, notify).await
            }
            K::Reference { reference } => self.drop_one::<Referenced>(reference, notify).await,
            K::WorkspaceBranches { workspace_id } => self.drop_one::<WorkspaceBranches>(workspace_id, notify).await,
            K::WorkspaceWorkerBuild { workspace_id } => {
                self.drop_one::<WorkspaceWorkerBuild>(workspace_id, notify).await
            }
            K::RepositoryReach { repo } => self.drop_one::<RepositoryReach>(repo, notify).await,
            K::GithubRepository { id } => self.drop_one::<GithubRepository>(id, notify).await,
            K::RepositoryUnlinked { repo } => self.drop_one::<RepositoryUnlinked>(repo, notify).await,
            K::GithubUsername { account } => self.drop_one::<GithubUsername>(account, notify).await,
            K::GithubAppSaid { app } => self.drop_one::<GithubAppSaid>(app, notify).await,
            K::GithubAppBot { app } => self.drop_one::<GithubAppBot>(app, notify).await,
            K::InstalledOn { account } => self.drop_one::<InstalledOn>(account, notify).await,
            K::ModelCatalog { list } => self.drop_one::<ModelCatalog>(list, notify).await,
            K::AccountIdentity { account } => self.drop_one::<AccountIdentity>(account, notify).await,
            K::AccountLimits { account } => self.drop_one::<AccountLimits>(account, notify).await,
            K::SessionContext { session_id } => {
                self.drop_one::<SessionContext>(self.session_key_for(session_id), notify).await
            }
            K::SessionTodos { session_id } => {
                self.drop_one::<SessionTodos>(self.session_key_for(session_id), notify).await
            }
            K::SessionToolServers { session_id } => {
                self.drop_one::<SessionToolServers>(self.session_key_for(session_id), notify).await
            }
            K::SessionCache { session_id } => {
                self.drop_one::<SessionCache>(self.session_key_for(session_id), notify).await
            }
            K::WaitRead { session_id, wait } => {
                self.drop_one::<WaitRead>(self.wait_key_for(session_id, wait), notify).await
            }
            K::ReleaseOffered => self.drop_one::<ReleaseOffered>((), notify).await,
            K::Unknown => Ok(()),
        }
    }

    pub async fn seed_github_profile(
        &self,
        account: GithubAccountId,
        profile: github::GithubProfile,
    ) -> Result<(), ApiError> {
        self.seed_one::<GithubProfile>(account, Observed::Current { value: profile }, false).await
    }

    fn session_key_for(&self, session_id: SessionId) -> SessionKey {
        let workspace_id = self
            .store
            .get_session(&session_id)
            .map_or_else(|_| WorkspaceId::from(""), |stored| stored.session.workspace_id);
        SessionKey { workspace_id, session_id }
    }

    fn wait_key_for(&self, session_id: SessionId, wait: WaitId) -> WaitKey {
        let SessionKey { workspace_id, session_id } = self.session_key_for(session_id);
        WaitKey { workspace_id, session_id, wait }
    }

    async fn seed_one<K: Kind>(&self, of: K::Of, observed: Observed<K::Value>, notify: bool) -> Result<(), ApiError> {
        let _changing = self.observations.changing.lock().await;
        let now = self.now_ms();
        let said = match observed {
            Observed::Current { value } => Said { value, current: true, as_of_ms: now, read_at_ms: now },
            Observed::AsOf { value, as_of_ms } => Said { value, current: false, as_of_ms, read_at_ms: as_of_ms },
            Observed::NotKnown | Observed::Unknown => return Ok(()),
        };
        let rev = self.blocking(Store::next_rev).await?;
        let notice = K::observation(&of, said.observed(), rev).map(ObservationNotice::Copy);
        K::table(&mut self.observations.tables.lock()).kept.insert(of, Kept { said, rev });
        if notify && let Some(notice) = notice {
            self.tell_of_observation(notice);
        }
        Ok(())
    }

    async fn drop_one<K: Kind>(&self, of: K::Of, notify: bool) -> Result<(), ApiError> {
        let _changing = self.observations.changing.lock().await;
        let rev = self.blocking(Store::next_rev).await?;
        K::table(&mut self.observations.tables.lock()).kept.remove(&of);
        if notify && let Some(observation) = K::key(&of) {
            self.tell_of_observation(ObservationNotice::Removed { observation, rev });
        }
        Ok(())
    }
}
