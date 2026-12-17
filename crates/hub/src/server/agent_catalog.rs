use protocol::client::agent_catalog::AgentCatalog;
use protocol::model::AgentDescription;
use rrpc::{Context, Error, HandlerResult};

use super::rpc::Service;
use crate::hub::Counted;

impl AgentCatalog for Service {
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
    }
}
