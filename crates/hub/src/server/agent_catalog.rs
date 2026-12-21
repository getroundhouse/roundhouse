use protocol::client::agent_catalog::{AgentCatalog, Catalog, Change, RefreshOutcome};
use protocol::model::ModelListKey;
use protocol::model_scale::ModelPreferences;
use rrpc::{Context, Error, Feed, HandlerResult, Result};

use super::lists::{List, failure};
use super::rpc::Service;
use crate::hub::{Counted, Hub};
use crate::store::Scan;

impl List for Catalog {
    type Change = Change;

    async fn read(hub: &Hub, scan: Scan) -> Result<(Self, Option<i64>)> {
        hub.model_choices(scan).await.map_err(|e| failure(e.code))
    }

    fn through(&self) -> u64 {
        self.through.get()
    }

    fn changes(&self, next: &Self) -> Option<Change> {
        let put: Vec<_> = next.entries.iter().filter(|row| self.entry(&row.key) != Some(row)).cloned().collect();
        let remove: Vec<_> =
            self.entries.iter().filter(|row| next.entry(&row.key).is_none()).map(|row| row.key.clone()).collect();
        let defaults = (self.defaults != next.defaults).then(|| next.defaults.clone());
        let agents = (self.agents != next.agents).then(|| next.agents.clone());
        let preferences = (self.preferences != next.preferences).then(|| next.preferences.clone()).flatten();
        let availability = (self.availability != next.availability).then(|| next.availability.clone()).flatten();
        (preferences.is_some()
            || !put.is_empty()
            || !remove.is_empty()
            || defaults.is_some()
            || agents.is_some()
            || availability.is_some())
        .then_some(Change { preferences, put, remove, defaults, agents, availability })
    }
}

impl AgentCatalog for Service {
    async fn current(&self, cx: Context) -> Result<Feed<Catalog, Change>> {
        self.list(cx, self.hub.catalog_changes()).await
    }

    async fn save_preferences(&self, cx: Context, preferences: ModelPreferences) -> HandlerResult<ModelPreferences> {
        let count = Counted::request(&self.hub);
        self.access.authorize().map_err(|e| failure(e.code))?;
        let (hub, access, deadline) = (self.hub.clone(), self.access.clone(), cx.deadline());
        let saved = crate::hub::off_thread(move || {
            let _count = count;
            hub.save_model_preferences(&access, preferences, deadline)
        })
        .await
        .map_err(|e| failure(e.code))?
        .ok_or(Error::Timeout)?;
        cx.reply(saved)
    }

    async fn refresh(&self, cx: Context, key: ModelListKey) -> HandlerResult<RefreshOutcome> {
        let _count = Counted::request(&self.hub);
        if self.access.authorize().is_err() {
            return Err(Error::Unauthorized);
        }
        let outcome = self.hub.refresh_model_catalog(key).await.map_err(|e| failure(e.code))?;
        cx.reply(outcome)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use protocol::client::v7::ClientToHub;
    use protocol::model::AgentKind;

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::server::tests::{WAIT, revocable_service};

    #[tokio::test]
    async fn a_revoked_connection_cannot_read_or_refresh_the_catalog() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = hub.updates.clients.connection();
        let (service, revoke) = revocable_service(hub, &client);
        let method = ClientToHub::spec().method("AgentCatalog.refresh").unwrap();
        let cx = Context::incoming(method, Instant::now() + WAIT, None, false).unwrap();

        revoke.send_replace(true);

        let key = ModelListKey::Static { agent: AgentKind::Claude };
        assert_eq!(service.refresh(cx, key).await.err(), Some(Error::Unauthorized));
        let method = ClientToHub::spec().method("AgentCatalog.current").unwrap();
        let cx = Context::incoming(method, Instant::now() + WAIT, None, true).unwrap();
        assert_eq!(service.current(cx).await.err(), Some(Error::Unauthorized));
    }
}
