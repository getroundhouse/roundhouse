use protocol::client::{ApiError, ErrorCode};
use protocol::model::limits::Limit;
use protocol::model::{
    AccountId, ChatId, FollowId, Observation, ObservationKey, Observed, ProviderDeclaration, ProviderName,
};

use super::changes::kept_only_with;
use super::github_kinds::{
    GithubAppBot, GithubAppSaid, GithubOwnerPicture, GithubRepository, GithubUsername, InstalledOn, RepositoryReach,
    RepositoryUnlinked,
};
use super::hub_kinds::ProviderDeclared;
use super::kept::{Changed, Said};
use super::kinds::{
    AccountIdentity, AccountLimits, ChatCache, ChatContext, ChatGoal, ChatKey, ChatTodos, ChatToolServers, Kind,
    ModelCatalog, Referenced, WaitKey, WaitRead, WorkspaceChanges, WorkspaceLines, WorkspacePullRequest,
    WorkspacePullRequestDetail, WorkspaceRepositoryUnseen,
};
use super::workspace_kinds::{WorkspaceBranches, WorkspaceWorkerBuild};
use crate::hub::Hub;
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
            O::ChatContext { chat_id, context, .. } => {
                self.seed_one::<ChatContext>(self.chat_key_for::<ChatContext>(&chat_id)?, context).await
            }
            O::ChatGoal { chat_id, goal, .. } => {
                self.seed_one::<ChatGoal>(self.chat_key_for::<ChatGoal>(&chat_id)?, goal).await
            }
            O::ChatTodos { chat_id, todos, .. } => {
                self.seed_one::<ChatTodos>(self.chat_key_for::<ChatTodos>(&chat_id)?, todos).await
            }
            O::ChatToolServers { chat_id, servers, .. } => {
                self.seed_one::<ChatToolServers>(self.chat_key_for::<ChatToolServers>(&chat_id)?, servers).await
            }
            O::ChatCache { chat_id, cache, .. } => {
                self.seed_one::<ChatCache>(self.chat_key_for::<ChatCache>(&chat_id)?, cache).await
            }
            O::WaitRead { chat_id, wait, read, .. } => {
                self.seed_one::<WaitRead>(self.wait_key_for::<WaitRead>(&chat_id, wait)?, read).await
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
            K::ChatContext { chat_id } => {
                self.drop_one::<ChatContext>(self.chat_key_for::<ChatContext>(&chat_id)?).await
            }
            K::ChatGoal { chat_id } => self.drop_one::<ChatGoal>(self.chat_key_for::<ChatGoal>(&chat_id)?).await,
            K::ChatTodos { chat_id } => self.drop_one::<ChatTodos>(self.chat_key_for::<ChatTodos>(&chat_id)?).await,
            K::ChatToolServers { chat_id } => {
                self.drop_one::<ChatToolServers>(self.chat_key_for::<ChatToolServers>(&chat_id)?).await
            }
            K::ChatCache { chat_id } => self.drop_one::<ChatCache>(self.chat_key_for::<ChatCache>(&chat_id)?).await,
            K::WaitRead { chat_id, wait } => {
                self.drop_one::<WaitRead>(self.wait_key_for::<WaitRead>(&chat_id, wait)?).await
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

    /// A chat that isn't there refuses the seed, as any record that isn't there does.
    fn chat_key_for<K: Kind>(&self, chat_id: &ChatId) -> Result<ChatKey, ApiError> {
        let workspace_id = match self.store.chat_workspace(chat_id) {
            Ok(workspace) => workspace,
            Err(StoreError::NotFound { .. }) => return Err(not_there::<K>(&Record::Chat(chat_id.clone()))),
            Err(e) => return Err(e.into()),
        };
        Ok(ChatKey { workspace_id, chat_id: chat_id.clone() })
    }

    fn wait_key_for<K: Kind>(&self, chat_id: &ChatId, wait: FollowId) -> Result<WaitKey, ApiError> {
        let ChatKey { workspace_id, chat_id } = self.chat_key_for::<K>(chat_id)?;
        Ok(WaitKey { workspace_id, chat_id, wait })
    }

    /// Keeps `limits` as what an agent under `account` last heard, or forgets what one did.
    pub async fn seed_limits(&self, account: AccountId, limits: Option<Vec<Limit>>) -> Result<(), ApiError> {
        let heard = limits.map_or(Observed::NotKnown, |value| Observed::AsOf { value, as_of_ms: self.now_ms() });
        self.seed_one::<AccountLimits>(account, heard).await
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
