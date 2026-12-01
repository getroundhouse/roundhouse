use protocol::client::admin;
use protocol::model::AgentDescription;

use super::{Connection, Result};

impl Connection {
    /// In the order a client offers them.
    pub fn agent_list(&self) -> Result<Vec<AgentDescription>> {
        Ok(self.call(admin::AgentList)?.agents)
    }

    /// The record, and each change of it after, comes on the feed, so a client follows it there by the key this gives.
    pub fn models_for(&self, asked: admin::ModelsFor) -> Result<protocol::model::ModelList> {
        self.call(asked)
    }
}
