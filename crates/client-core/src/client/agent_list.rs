use std::time::Instant;

use protocol::client::admin;
use protocol::client::agent_catalog::{AgentCatalogClient, RefreshOutcome};
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::{AgentDescription, ModelListKey};
use protocol::model_scale::ModelPreferences;

use super::{ClientError, Connection, Result};
use crate::{Hub, Reply};

impl Connection {
    /// In the order a client offers them.
    pub fn agent_list(&self) -> Result<Vec<AgentDescription>> {
        if self.application_client().is_none() {
            // Goes at client protocol 7. Only a connection negotiated on 6 needs the JSON request.
            return Ok(self.call(admin::AgentList)?.agents);
        }
        if self.is_disconnected() {
            return Err(rrpc::Error::Disconnected.into());
        }
        let answer = self.snapshot(|client| AgentCatalogClient::new(client).current().snapshot());
        // Neither a list nor a refusal from a retired connection belongs to its replacement.
        if self.is_disconnected() {
            return Err(rrpc::Error::Disconnected.into());
        }
        answer.map(|catalog| catalog.agents).map_err(Into::into)
    }

    /// Ask the hub to refresh one dynamic model catalog entry (e.g. Retry after failure).
    pub fn refresh_models(&self, key: ModelListKey) -> Result<RefreshOutcome> {
        self.refresh_models_until(key, Instant::now() + RPC_TIMEOUT)
    }

    pub(crate) fn refresh_models_until(&self, key: ModelListKey, deadline: Instant) -> Result<RefreshOutcome> {
        if self.is_disconnected() {
            return Err(rrpc::Error::Disconnected.into());
        }
        let client = self.application_client().ok_or(rrpc::Error::Unsupported)?;
        let call = AgentCatalogClient::new(client.clone()).refresh(key).until(deadline);
        call.enqueue().and_then(rrpc::CommandReply::wait).map_err(ClientError::from)
    }
}

impl Hub {
    /// Save against the revision last seen on the catalog subscription.
    pub fn save_model_preferences(&self, preferences: ModelPreferences) -> Reply<ModelPreferences> {
        let Ok(connection) = self.ready() else { return Reply::now(Err(rrpc::Error::Disconnected.into())) };
        connection.start(move |connection| {
            let client = connection.application_client().ok_or(rrpc::Error::Unsupported)?;
            AgentCatalogClient::new(client.clone())
                .save_preferences(preferences)
                .enqueue()
                .and_then(rrpc::CommandReply::wait)
                .map_err(ClientError::from)
        })
    }

    /// On a background thread, outside the commands that must finish before exit.
    /// Triggers a refresh of one dynamic model catalog entry. Updates arrive for whoever follows the catalog with
    /// [`Hub::watch`].
    pub fn refresh_models(&self, key: ModelListKey) -> Reply<RefreshOutcome> {
        let Ok(connection) = self.ready() else { return Reply::now(Err(rrpc::Error::Disconnected.into())) };
        let deadline = Instant::now() + RPC_TIMEOUT;
        Reply::without_exit_wait(move || connection.refresh_models_until(key, deadline))
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::v7::ClientToHub;
    use protocol::model::AgentKind;

    use super::*;
    use crate::client::queries::{Peer, control_pipe};

    fn key() -> ModelListKey {
        ModelListKey::Preflight { agent: AgentKind::Codex, provider: "local".into(), account: None, cli_version: None }
    }

    #[test]
    fn refresh_models_on_client_six_returns_unsupported() {
        let (connection, _) = control_pipe("phone");
        assert!(connection.refresh_models(key()).unwrap_err().is_unsupported());
    }

    #[test]
    fn a_dropped_refresh_doesnt_hold_up_exit() {
        let (connection, _) = control_pipe("phone");
        let (send, requests) = flume::unbounded();
        connection.use_client_seven(ClientToHub::client(Peer(send)), |_| panic!("unexpected subscription")).unwrap();
        let kept = std::sync::Arc::new(crate::hub::Kept::new());
        kept.set_ready(Some(connection.clone()));
        let hub = Hub::of(kept);
        let pending = hub.refresh_models(key());
        let query = requests.recv_timeout(waiting::LIMIT).unwrap();
        assert_eq!(query.request.method.name, "AgentCatalog.refresh");
        drop(pending);
        assert!(connection.commands().finished().try_recv().is_ok());
        query.respond.send(rrpc::encode(RefreshOutcome::Started)).unwrap();
        connection.disconnect();
    }
}
