use protocol::client::agent_catalog::{AgentCatalog, Catalog, Change};
use protocol::model::AgentDescription;
use rrpc::{Context, Error, Feed, HandlerResult, Result};

use super::lists::{List, failure};
use super::rpc::Service;
use crate::hub::{Counted, Hub};
use crate::incoming::ClientAccess;

impl List for Catalog {
    type Change = Change;

    async fn read(hub: &Hub, access: &ClientAccess) -> Result<(Self, Option<i64>)> {
        access.authorize().map_err(|_| Error::Unauthorized)?;
        let catalog = hub.model_choices().await.map_err(|e| failure(e.code))?;
        access.authorize().map_err(|_| Error::Unauthorized)?;
        Ok(catalog)
    }

    fn through(&self) -> u64 {
        self.through.get()
    }

    fn changes(&self, next: &Self) -> Option<Change> {
        let put: Vec<_> = next.entries.iter().filter(|row| self.entry(&row.key) != Some(row)).cloned().collect();
        let remove: Vec<_> =
            self.entries.iter().filter(|row| next.entry(&row.key).is_none()).map(|row| row.key.clone()).collect();
        (!put.is_empty() || !remove.is_empty()).then_some(Change { put, remove })
    }
}

impl AgentCatalog for Service {
    async fn current(&self, cx: Context) -> Result<Feed<Catalog, Change>> {
        self.list(cx, self.hub.catalog_changes()).await
    }

    fn agent_list(&self, cx: Context) -> impl Future<Output = HandlerResult<Vec<AgentDescription>>> {
        let _count = Counted::request(&self.hub);
        std::future::ready(if self.access.authorize().is_err() {
            Err(Error::Unauthorized)
        } else {
            cx.reply(self.hub.agent_list())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use protocol::client::v7::ClientToHub;

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::server::tests::{WAIT, revocable_service};

    #[tokio::test]
    async fn a_revoked_connection_cannot_read_the_catalog() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = hub.updates.clients.connection();
        let (service, revoke) = revocable_service(hub, &client);
        let method = ClientToHub::spec().method("AgentCatalog.agent_list").unwrap();
        let cx = Context::incoming(method, Instant::now() + WAIT, None, &[], None, false).unwrap();

        revoke.send_replace(true);

        assert_eq!(service.agent_list(cx).await.err(), Some(Error::Unauthorized));
        let method = ClientToHub::spec().method("AgentCatalog.current").unwrap();
        let cx = Context::incoming(method, Instant::now() + WAIT, None, &[], None, true).unwrap();
        assert_eq!(service.current(cx).await.err(), Some(Error::Unauthorized));
    }
}
