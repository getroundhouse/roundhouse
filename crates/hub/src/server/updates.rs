use protocol::client::updates::{HubUpdates, UpdateStatus};
use rrpc::{Context, Error, Feed, Result};

use super::lists::List;
use super::rpc::Service;
use crate::hub::Hub;
use crate::incoming::ClientAccess;

impl HubUpdates for Service {
    async fn current(&self, cx: Context) -> Result<Feed<UpdateStatus, UpdateStatus>> {
        self.list(cx, self.hub.updates.changes()).await
    }
}

impl List for UpdateStatus {
    type Change = Self;

    fn read(hub: &Hub, access: &ClientAccess) -> impl Future<Output = Result<(Self, Option<i64>)>> {
        std::future::ready(access.authorize().map_err(|_| Error::Unauthorized).map(|()| (hub.updates.current(), None)))
    }

    fn through(&self) -> u64 {
        self.through.get()
    }

    fn changes(&self, next: &Self) -> Option<Self> {
        Some(next.clone())
    }
}

#[cfg(test)]
#[tokio::test]
async fn a_revoked_client_cannot_read_updates_even_before_the_connection_closes() {
    let dir = tempfile::tempdir().unwrap();
    let hub = crate::hub::tests::hub_in(dir.path());
    let access = ClientAccess { key: "phone".into(), revoked: tokio::sync::watch::channel(true).1 };
    assert_eq!(UpdateStatus::read(&hub, &access).await, Err(Error::Unauthorized));
}
