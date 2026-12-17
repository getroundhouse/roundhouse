use protocol::client::admin;
use protocol::client::agent_catalog::AgentCatalogClient;
use protocol::model::AgentDescription;

use super::{ClientError, Connection, Result};

impl Connection {
    /// In the order a client offers them.
    pub fn agent_list(&self) -> Result<Vec<AgentDescription>> {
        let Some(client) = self.application_client() else {
            // Goes at client protocol 7. Only a connection negotiated on 6 needs the JSON request.
            return Ok(self.call(admin::AgentList)?.agents);
        };
        if self.is_disconnected() {
            return Err(ClientError::Disconnected);
        }
        let answer = AgentCatalogClient::new(client.clone()).agent_list().enqueue().and_then(rrpc::Pending::wait);
        // Neither a list nor a refusal from a retired connection belongs to its replacement.
        if self.is_disconnected() {
            return Err(ClientError::Disconnected);
        }
        answer.map_err(Into::into)
    }

    /// The record, and each change of it after, comes on the feed, so a client follows it there by the key this gives.
    pub fn models_for(&self, asked: admin::ModelsFor) -> Result<protocol::model::ModelList> {
        self.call(asked)
    }
}
