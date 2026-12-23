use protocol::client::admin;
use protocol::client::agent_catalog::AgentCatalogClient;
use protocol::model::AgentDescription;

use super::{Connection, Result};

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
}
