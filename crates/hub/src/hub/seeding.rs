//! Narrow seeding primitives on [`Hub`] for in-memory tests, keeping rich fixture builders outside `hub`.

use std::sync::Arc;

use protocol::capability::settings::ModelCatalog;
use protocol::client::{ApiError, HubNotice};
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{
    Account, AccountDefault, AttachmentId, BranchName, DeviceId, GithubAccount, GithubApp, GithubRepositoryName,
    GithubSettings, GithubSignIn, GithubToken, InstanceId, IssueNumber, LoginToken, ModelList, ModelLookup,
    Observation, Observed, Reference, RepoId, RunId, SessionId, ToolServer, WorkspaceId,
};
use protocol::pairing::{Device, PairingCode};
use protocol::tail::Tail;

use super::Hub;
use crate::attachment_files::FileFor;
use crate::github_cache::Item;
use crate::session::{CarriedOver, LiveSession, Starting};
use crate::store::Store;
use crate::worker_link::{WorkerEnd, WorkerLink};

impl Hub {
    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    pub fn seed_attachment(&self, kept_for: FileFor, id: AttachmentId, data: Vec<u8>) -> Result<(), ApiError> {
        self.attachment_files.seed(kept_for, id, data)
    }

    pub fn seed_device(
        &self,
        id: &DeviceId,
        name: String,
        paired_at_ms: i64,
        last_seen_ms: i64,
    ) -> Result<(), ApiError> {
        self.store.add_paired_device(id.as_str(), paired_at_ms)?;
        self.store.paired_device_seen(id.as_str(), last_seen_ms)?;
        self.authorized_clients.seed(id.as_str().to_string(), name)
    }

    pub fn seed_account(&self, account: &Account, token: Option<LoginToken>) -> Result<(), ApiError> {
        self.logins.seed_account(account, token)
    }

    pub fn seed_account_default(&self, default: &AccountDefault) -> Result<(), ApiError> {
        self.store.seed_account_default(default)?;
        Ok(())
    }

    pub fn seed_github_settings(&self, settings: &GithubSettings) -> Result<(), ApiError> {
        self.store.seed_github_settings(settings)?;
        self.github_logins.republish(self.now_ms());
        Ok(())
    }

    pub fn seed_github_account(&self, account: &GithubAccount, token: Option<GithubToken>) -> Result<(), ApiError> {
        self.github_logins.seed_account(account, token, self.now_ms())
    }

    pub fn seed_github_app(&self, app: &GithubApp) -> Result<(), ApiError> {
        self.github_logins.seed_app(app, self.now_ms())
    }

    pub fn seed_github_sign_in(&self, sign_in: &GithubSignIn) -> Result<(), ApiError> {
        self.store.seed_github_sign_in(sign_in)?;
        Ok(())
    }

    pub fn seed_tool_server(&self, server: &ToolServer, projects: Option<&[RepoId]>) -> Result<(), ApiError> {
        self.tool_servers.seed_server(server, projects)
    }

    pub async fn seed_model_list(
        &self,
        list: ModelList,
        catalog: Option<ModelCatalog>,
        notify: bool,
    ) -> Result<(), ApiError> {
        let rev = self.blocking(Store::next_rev).await?;
        let answered = matches!(list.lookup, ModelLookup::Answered);
        let key = list.key.clone();
        let seeded = self.model_lists.seed(ModelList { rev, ..list }, answered).await;
        if let Some(catalog) = catalog {
            let observation = Observation::ModelCatalog {
                list: key,
                catalog: Observed::AsOf { value: catalog, as_of_ms: self.now_ms() },
                rev,
            };
            self.seed_observation(observation, notify).await?;
        }
        if notify {
            self.notify(HubNotice::ModelList(seeded));
        }
        Ok(())
    }

    pub fn seed_github_cache_summary(
        &self,
        repository: &GithubRepositoryName,
        number: IssueNumber,
        found: Option<Reference>,
        read_at_ms: i64,
    ) {
        self.github_cache.keep(vec![(Item::new(repository, number), Ok(found))], read_at_ms);
    }

    pub fn seed_github_cache_pulls(&self, pulls: Vec<github::FacetsRead>) {
        self.github_cache.keep_pulls(pulls);
    }

    pub fn seed_github_cache_rules(
        &self,
        rules: Vec<(GithubRepositoryName, BranchName, github::Rules)>,
        read_at_ms: i64,
    ) {
        self.github_cache.keep_rules(rules, read_at_ms);
    }

    /// Opens an in-memory worker link wired into this hub's real `read_frames` and `acknowledge` pipeline without
    /// registering it in the hub's worker map; used by [`super::WorkerOpener`] inside [`Hub::ensure_worker`].
    pub fn open_in_memory_worker(
        self: &Arc<Self>,
        workspace_id: WorkspaceId,
        instance_id: InstanceId,
    ) -> Result<(Arc<WorkerLink>, WorkerEnd), ApiError> {
        let (_, provider) = self.providers.for_new_workspace()?;
        let build = Some(self.build.version().to_owned());
        Ok(WorkerLink::in_memory(self, provider, workspace_id, instance_id, crate::versions::WORKERS.newest, build))
    }

    /// Opens and registers a kept in-memory worker link for `workspace_id`, marking its instance cleared so
    /// [`Hub::ensure_worker`] returns it immediately.
    pub async fn attach_in_memory_worker(
        self: &Arc<Self>,
        workspace_id: WorkspaceId,
        instance_id: InstanceId,
    ) -> Result<(Arc<WorkerLink>, WorkerEnd), ApiError> {
        let (link, end) = self.open_in_memory_worker(workspace_id.clone(), instance_id)?;
        link.keep();
        *self.worker_gate(&workspace_id).lock().await = true;
        self.workers.lock().insert(workspace_id, Arc::clone(&link));
        Ok((link, end))
    }

    /// Loads `session_id` into the hub's live session table, optionally carrying over an active agent run on `link`
    /// and seeding an in-progress [`Tail`].
    pub async fn seed_session_live(
        self: &Arc<Self>,
        session_id: &SessionId,
        link: Option<&WorkerLink>,
        run: Option<RunId>,
        tail: Option<Tail>,
    ) -> Result<(), ApiError> {
        let owned = session_id.clone();
        let starting = self.blocking(move |store| Starting::read(store, &owned)).await?;
        let carried =
            link.zip(run).map(|(link, run)| CarriedOver { link: link.id, run, recorded: None, untaken: Vec::new() });
        let live = self.sessions.lock().keep(session_id, || LiveSession::start(self, starting, carried))?;
        if let Some(tail) = tail {
            live.seed_tail(tail);
        }
        Ok(())
    }

    /// Appends a single event into `Store` and notifies live session subscribers so the pump sends it out.
    pub async fn seed_live_event(
        self: &Arc<Self>,
        session_id: &SessionId,
        ts_ms: i64,
        body: EventBody,
    ) -> Result<SessionEvent, ApiError> {
        let owned = session_id.clone();
        let event = self
            .blocking(move |store| {
                let mut recorded = store.seed_events(&owned, &[(ts_ms, body)])?;
                recorded
                    .pop()
                    .ok_or_else(|| crate::store::StoreError::NotFound { kind: "event", id: owned.to_string() })
            })
            .await?;
        if let Some(live) = self.sessions.lock().live.get(session_id).cloned() {
            live.note_seeded_event(event.seq, event.subagent.clone());
        }
        Ok(event)
    }

    /// Completes pairing for `code` in-process, resolving any pending `PairingWait` natively on this hub.
    pub async fn seed_pair_device(&self, code: &PairingCode, device_name: &str, key: &str) -> Result<Device, ApiError> {
        self.pair_by_key(code, device_name, key).await
    }
}
