use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    AccountId, FollowId, Observation, ObservationKey, Observed, ProviderDeclaration, ProviderName, SessionId,
    UsageLimit,
};

use super::changes::kept_only_with;
use super::github_kinds::{
    GithubAppBot, GithubAppSaid, GithubOwnerPicture, GithubRepository, GithubUsername, InstalledOn, RepositoryReach,
    RepositoryUnlinked,
};
use super::hub_kinds::ProviderDeclared;
use super::kept::{Changed, Said};
use super::kinds::{
    AccountIdentity, AccountLimits, Kind, ModelCatalog, Referenced, SessionCache, SessionContext, SessionGoal,
    SessionKey, SessionTodos, SessionToolServers, WaitKey, WaitRead, WorkspaceChanges, WorkspaceLines,
    WorkspacePullRequest, WorkspacePullRequestDetail, WorkspaceRepositoryUnseen,
};
use super::workspace_kinds::{WorkspaceBranches, WorkspaceWorkerBuild};
use crate::hub::Hub;
use crate::hub::accounts::from_fixed_windows;
use crate::store::{Record, Store, StoreError};

impl Hub {
    /// Keeps a pre-built observation under a real revision, preserving [`Observed::Current`] vs [`Observed::AsOf`].
    pub async fn seed_observation(&self, observation: Observation) -> Result<(), ApiError> {
        use Observation as O;
        match observation {
            O::WorkspaceLines { workspace_id, lines, .. } => self.seed_one::<WorkspaceLines>(workspace_id, lines).await,
            O::WorkspaceChanges { workspace_id, changes, .. } => {
                self.seed_one::<WorkspaceChanges>(workspace_id, changes).await
            }
            O::WorkspacePullRequest { workspace_id, pull_request, .. } => {
                self.seed_one::<WorkspacePullRequest>(workspace_id, pull_request).await
            }
            O::WorkspacePullRequestDetail { workspace_id, detail, .. } => {
                self.seed_one::<WorkspacePullRequestDetail>(workspace_id, detail).await
            }
            O::WorkspaceRepositoryUnseen { workspace_id, unseen, .. } => {
                self.seed_one::<WorkspaceRepositoryUnseen>(workspace_id, unseen).await
            }
            O::Reference { reference, said, .. } => self.seed_one::<Referenced>(reference, said).await,
            O::WorkspaceBranches { workspace_id, branches, .. } => {
                self.seed_one::<WorkspaceBranches>(workspace_id, branches).await
            }
            O::WorkspaceWorkerBuild { workspace_id, build, .. } => {
                self.seed_one::<WorkspaceWorkerBuild>(workspace_id, build).await
            }
            O::RepositoryReach { repo, reach, .. } => self.seed_one::<RepositoryReach>(repo, reach).await,
            O::GithubOwnerPicture { owner, url, .. } => self.seed_one::<GithubOwnerPicture>(owner, url).await,
            O::GithubRepository { id, said, .. } => self.seed_one::<GithubRepository>(id, said).await,
            O::RepositoryUnlinked { repo, why, .. } => self.seed_one::<RepositoryUnlinked>(repo, why).await,
            O::GithubUsername { account, username, .. } => self.seed_one::<GithubUsername>(account, username).await,
            O::GithubAppSaid { app, said, .. } => self.seed_one::<GithubAppSaid>(app, said).await,
            O::GithubAppBot { app, bot, .. } => self.seed_one::<GithubAppBot>(app, bot).await,
            O::InstalledOn { account, on, .. } => self.seed_one::<InstalledOn>(account, on).await,
            O::ModelCatalog { list, catalog, .. } => self.seed_one::<ModelCatalog>(list, catalog).await,
            O::AccountIdentity { account, identity, .. } => self.seed_one::<AccountIdentity>(account, identity).await,
            O::AccountLimits { account, limits, .. } => self.seed_limits(account, limits).await,
            O::SessionContext { session_id, context, .. } => {
                self.seed_one::<SessionContext>(self.session_key_for::<SessionContext>(&session_id)?, context).await
            }
            O::SessionGoal { session_id, goal, .. } => {
                self.seed_one::<SessionGoal>(self.session_key_for::<SessionGoal>(&session_id)?, goal).await
            }
            O::SessionTodos { session_id, todos, .. } => {
                self.seed_one::<SessionTodos>(self.session_key_for::<SessionTodos>(&session_id)?, todos).await
            }
            O::SessionToolServers { session_id, servers, .. } => {
                self.seed_one::<SessionToolServers>(self.session_key_for::<SessionToolServers>(&session_id)?, servers)
                    .await
            }
            O::SessionCache { session_id, cache, .. } => {
                self.seed_one::<SessionCache>(self.session_key_for::<SessionCache>(&session_id)?, cache).await
            }
            O::WaitRead { session_id, wait, read, .. } => {
                self.seed_one::<WaitRead>(self.wait_key_for::<WaitRead>(&session_id, wait)?, read).await
            }
            O::ProviderDeclared { name, declaration, .. } => self.seed_provider(name, declaration).await,
            O::Unknown => Ok(()),
        }
    }

    /// Removes a seeded observation by key under a real revision.
    pub async fn seed_observation_removed(&self, key: ObservationKey) -> Result<(), ApiError> {
        use ObservationKey as K;
        match key {
            K::WorkspaceLines { workspace_id } => self.drop_one::<WorkspaceLines>(workspace_id).await,
            K::WorkspaceChanges { workspace_id } => self.drop_one::<WorkspaceChanges>(workspace_id).await,
            K::WorkspacePullRequest { workspace_id } => self.drop_one::<WorkspacePullRequest>(workspace_id).await,
            K::WorkspacePullRequestDetail { workspace_id } => {
                self.drop_one::<WorkspacePullRequestDetail>(workspace_id).await
            }
            K::WorkspaceRepositoryUnseen { workspace_id } => {
                self.drop_one::<WorkspaceRepositoryUnseen>(workspace_id).await
            }
            K::Reference { reference } => self.drop_one::<Referenced>(reference).await,
            K::WorkspaceBranches { workspace_id } => self.drop_one::<WorkspaceBranches>(workspace_id).await,
            K::WorkspaceWorkerBuild { workspace_id } => self.drop_one::<WorkspaceWorkerBuild>(workspace_id).await,
            K::RepositoryReach { repo } => self.drop_one::<RepositoryReach>(repo).await,
            K::GithubOwnerPicture { owner } => self.drop_one::<GithubOwnerPicture>(owner).await,
            K::GithubRepository { id } => self.drop_one::<GithubRepository>(id).await,
            K::RepositoryUnlinked { repo } => self.drop_one::<RepositoryUnlinked>(repo).await,
            K::GithubUsername { account } => self.drop_one::<GithubUsername>(account).await,
            K::GithubAppSaid { app } => self.drop_one::<GithubAppSaid>(app).await,
            K::GithubAppBot { app } => self.drop_one::<GithubAppBot>(app).await,
            K::InstalledOn { account } => self.drop_one::<InstalledOn>(account).await,
            K::ModelCatalog { list } => self.drop_one::<ModelCatalog>(list).await,
            K::AccountIdentity { account } => self.drop_one::<AccountIdentity>(account).await,
            K::AccountLimits { account } => self.drop_one::<AccountLimits>(account).await,
            K::SessionContext { session_id } => {
                self.drop_one::<SessionContext>(self.session_key_for::<SessionContext>(&session_id)?).await
            }
            K::SessionGoal { session_id } => {
                self.drop_one::<SessionGoal>(self.session_key_for::<SessionGoal>(&session_id)?).await
            }
            K::SessionTodos { session_id } => {
                self.drop_one::<SessionTodos>(self.session_key_for::<SessionTodos>(&session_id)?).await
            }
            K::SessionToolServers { session_id } => {
                self.drop_one::<SessionToolServers>(self.session_key_for::<SessionToolServers>(&session_id)?).await
            }
            K::SessionCache { session_id } => {
                self.drop_one::<SessionCache>(self.session_key_for::<SessionCache>(&session_id)?).await
            }
            K::WaitRead { session_id, wait } => {
                self.drop_one::<WaitRead>(self.wait_key_for::<WaitRead>(&session_id, wait)?).await
            }
            K::ProviderDeclared { name } => self.seed_provider(name, Observed::NotKnown).await,
            K::Unknown => Ok(()),
        }
    }

    // Seeding bypasses the handshake. Record under the same lock, then wake the list as report_provider does.
    async fn seed_provider(
        &self,
        name: ProviderName,
        declaration: Observed<ProviderDeclaration>,
    ) -> Result<(), ApiError> {
        let records = self.provider_records.lock().await;
        self.seed_one::<ProviderDeclared>(name, declaration).await?;
        drop(records);
        self.provider_changes.send_replace(());
        Ok(())
    }

    /// A session that isn't there refuses the seed, as any record that isn't there does.
    fn session_key_for<K: Kind>(&self, session_id: &SessionId) -> Result<SessionKey, ApiError> {
        let workspace_id = match self.store.get_session(session_id) {
            Ok(stored) => stored.session.workspace_id,
            Err(StoreError::NotFound { .. }) => return Err(not_there::<K>(&Record::Session(session_id.clone()))),
            Err(e) => return Err(e.into()),
        };
        Ok(SessionKey { workspace_id, session_id: session_id.clone() })
    }

    fn wait_key_for<K: Kind>(&self, session_id: &SessionId, wait: FollowId) -> Result<WaitKey, ApiError> {
        let SessionKey { workspace_id, session_id } = self.session_key_for::<K>(session_id)?;
        Ok(WaitKey { workspace_id, session_id, wait })
    }

    /// Keeps what it's given as it's given, current or not, through what keeps and tells of every change.
    /// A seed says limits over the fixed windows, as the records feed does.
    async fn seed_limits(&self, account: AccountId, limits: Observed<Vec<UsageLimit>>) -> Result<(), ApiError> {
        let kept = |limits: Vec<UsageLimit>| limits.iter().filter_map(from_fixed_windows).collect();
        let limits = match limits {
            Observed::Current { value } => Observed::Current { value: kept(value) },
            Observed::AsOf { value, as_of_ms } => Observed::AsOf { value: kept(value), as_of_ms },
            Observed::NotKnown => Observed::NotKnown,
            Observed::Unknown => Observed::Unknown,
        };
        self.seed_one::<AccountLimits>(account, limits).await
    }

    async fn seed_one<K: Kind>(&self, of: K::Of, observed: Observed<K::Value>) -> Result<(), ApiError> {
        let now = self.now_ms();
        let said = match observed {
            Observed::Current { value } => Said { value, current: true, as_of_ms: now, read_at_ms: now },
            Observed::AsOf { value, as_of_ms } => Said { value, current: false, as_of_ms, read_at_ms: as_of_ms },
            Observed::NotKnown => return self.drop_one::<K>(of).await,
            Observed::Unknown => return Ok(()),
        };
        self.seed_changed::<K>(of, Changed::Says(said)).await
    }

    async fn drop_one<K: Kind>(&self, of: K::Of) -> Result<(), ApiError> {
        self.seed_changed::<K>(of, Changed::Gone).await
    }

    /// Refused when what it says goes with a record that isn't there, of which the hub keeps nothing.
    async fn seed_changed<K: Kind>(&self, of: K::Of, changed: Changed<K::Value>) -> Result<(), ApiError> {
        let _changing = self.observations.changing.lock().await;
        let rev = match kept_only_with::<K>(&of, &changed) {
            Some(record) => {
                let asked = record.clone();
                let rev = self.blocking(move |store| store.next_rev_while_there(Some(&asked))).await?;
                rev.ok_or_else(|| not_there::<K>(&record))?
            }
            None => self.blocking(Store::next_rev).await?,
        };
        self.keep_changed::<K>(&of, changed, rev);
        Ok(())
    }
}

fn not_there<K: Kind>(record: &Record) -> ApiError {
    ApiError::new(ErrorCode::NotFound, format!("seeded {} of {record:?}, which isn't there", K::FORM.table))
}
