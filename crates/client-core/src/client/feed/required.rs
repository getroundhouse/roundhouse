use std::sync::Arc;
use std::time::Instant;

use parking_lot::Mutex;
use protocol::client::agent_catalog::{AgentCatalogClient, Catalog};
use protocol::client::hub::HubClient;
use protocol::client::roundhouse_link::{PublicAddressStatus, RoundhouseLinkClient};
use protocol::client::switches::{HubSwitchesClient, Switches};
use protocol::client::system_permissions::LastSystemPermissions;
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::Rev;
use rrpc::Error;

use super::super::{ClientError, Connection, ListWatch, Lists, Result};
use crate::Agents;

/// What a connection waits for beside the records before it's ready, so a view that draws from any of these has it from
/// its first frame. Holding them keeps them up to date, over every connection, for each view that reads the same.
pub(super) struct Required {
    catalog: ListWatch<Catalog>,
    switches: ListWatch<Switches>,
    system_permissions: ListWatch<LastSystemPermissions>,
    public_address: ListWatch<PublicAddressStatus>,
}

impl Required {
    /// Asks for them all at once.
    pub(super) fn follow(lists: &Mutex<Lists>) -> Self {
        let client = lists.lock().subscriptions.client::<rrpc::Client>();
        Self {
            catalog: ListWatch::new(AgentCatalogClient::new(client.clone()).current()),
            switches: ListWatch::new(HubSwitchesClient::new(client.clone()).current()),
            system_permissions: ListWatch::new(HubClient::new(client.clone()).system_permissions()),
            public_address: ListWatch::new(RoundhouseLinkClient::new(client).public_address()),
        }
    }

    /// Returns the hub's agents once each has come on `connection`. A hub that can't give one leaves the rest usable. A
    /// timeout, a lost connection or revoked access fails startup.
    pub(super) fn wait(&self, connection: &Connection) -> Result<Agents> {
        let until = Instant::now() + INITIAL_READ;
        let catalog = came(connection, &self.catalog, until);
        for came in [
            came(connection, &self.switches, until).map(drop),
            came(connection, &self.system_permissions, until).map(drop),
            came(connection, &self.public_address, until).map(drop),
        ] {
            came.or_else(|error| if error.ends_startup() { Err(error) } else { Ok(()) })?;
        }
        Agents::said(catalog.map(|catalog| catalog.agents.clone()))
    }
}

/// Neither a list nor a refusal that a retired connection was waiting for belongs to its replacement.
fn came<S: rrpc::Message + Sync>(connection: &Connection, list: &ListWatch<S>, until: Instant) -> Result<Arc<S>> {
    let came = list.wait_through(Rev::default(), until);
    if connection.is_disconnected() {
        return Err(Error::Disconnected.into());
    }
    came.map_err(ClientError::from)
}
