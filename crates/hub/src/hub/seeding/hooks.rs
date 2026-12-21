//! What a test reads the hub through, and drives it by, where it can't from outside.

use std::sync::Arc;
use std::time::{Duration, Instant};

use protocol::attachment::{Attachment, AttachmentBytes};
use protocol::client::ApiError;
use protocol::client::account_limits::Heard;
use protocol::client::pairing::PairedDevice;
use protocol::model::{Level, Observation, Records, SessionId, WorkspaceId};
use protocol::pairing::PairingCode;

use super::super::Hub;
use crate::attachment_files::FileFor;
use crate::store::{AddedBy, Scan, Store};

impl Hub {
    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    /// An in-memory hub has no server loop to take this signal and start shutdown.
    pub async fn shutdown_requested(&self) {
        self.shutdown.notified().await;
    }

    /// Keep an edit from replying after the store commits it.
    pub fn hold_switch_publication(&self) -> tokio::sync::watch::Ref<'_, ()> {
        self.switch_changes.borrow()
    }

    /// Closing a dialog leaves the invitation usable, so only its subscriber count shows the wait ended.
    pub fn pairing_watchers(&self) -> usize {
        self.remote.codes.lock().watchers()
    }

    /// What a device that dials to pair with `code` reaches, for a hub with no iroh endpoint to dial: lists `key`
    /// under `device_name`, and wakes whoever waits on the code.
    pub async fn pair_device(
        &self,
        code: &PairingCode,
        device_name: &str,
        key: &str,
    ) -> Result<PairedDevice, ApiError> {
        self.pair_by_key(code, device_name, key, None).await.map(|(device, _)| device)
    }

    /// A quiet subscription gives the window no other way to check that closing a dialog released it.
    pub fn provider_readers(&self) -> usize {
        self.provider_changes.receiver_count()
    }

    /// Every record, as a client following the hub's level is first sent them.
    pub async fn records(&self) -> Result<Records, ApiError> {
        self.records_list().await
    }

    /// Each account's limits, as a client reading them is first told them.
    pub async fn limits_listed(&self) -> Result<Heard, ApiError> {
        let until = Arc::new(Instant::now() + Duration::from_secs(5));
        self.limits_heard(Scan::new(&until)).await
    }

    /// The observations at `level`, as a client following it is first told them.
    pub async fn observations_listed(&self, level: &Level) -> Result<Vec<Observation>, ApiError> {
        Ok(self.observations_at(level).await?.0)
    }

    /// Keeps a file in the chat as one an agent's tool or text gives the hub is kept, which no client can ask for.
    pub async fn keep_file_from_agent(
        &self,
        session: &SessionId,
        file: &Attachment,
        data: AttachmentBytes,
    ) -> Result<Attachment, ApiError> {
        let Attachment { id, name, media_type, .. } = file.clone();
        self.file_add(FileFor::Session(session.clone()), id, name, media_type, data, AddedBy::Agent).await
    }

    /// Connects the workspace's worker through its provider without exposing the hub's worker link.
    pub async fn ensure_workspace_worker(self: &Arc<Self>, workspace_id: &WorkspaceId) -> Result<(), ApiError> {
        self.ensure_worker(workspace_id).await.map(|_| ())
    }

    pub async fn test_check_tool_sign_ins(self: &Arc<Self>, now_ms: i64) {
        self.check_tool_sign_ins(now_ms).await;
    }

    /// Spawns the event-driven task that broadcasts `HubNotice::HubSettings` whenever `GithubLogins` records a new
    /// `SentCredential`, matching `Hub::run` without any background polling.
    pub fn spawn_credential_notices(self: &Arc<Self>) -> tokio::task::JoinHandle<()> {
        tokio::spawn(self.tell_of_what_workers_are_sent())
    }
}
