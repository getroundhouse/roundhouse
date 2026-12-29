use protocol::client::roundhouse_link::{PublicAddressStatus, RoundhouseLink};
use rrpc::{Context, Feed, HandlerResult, Result};

use super::lists::List;
use super::rpc::Service;
use crate::hub::Hub;
use crate::store::Scan;

impl RoundhouseLink for Service {
    async fn public_address(&self, cx: Context) -> Result<Feed<PublicAddressStatus, PublicAddressStatus>> {
        self.list(cx, self.hub.public_address.changes()).await
    }

    fn try_public_address(&self, cx: Context) -> impl Future<Output = HandlerResult<()>> {
        std::future::ready(self.access.registered().and_then(|()| {
            self.hub.public_address.try_now();
            cx.reply(())
        }))
    }
}

impl List for PublicAddressStatus {
    type Change = Self;

    fn read(hub: &Hub, _scan: Scan) -> impl Future<Output = Result<(Self, Option<i64>)>> {
        std::future::ready(Ok((hub.public_address.status(), None)))
    }

    fn through(&self) -> u64 {
        self.through.get()
    }

    fn changes(&self, next: &Self) -> Option<Self> {
        (self != next).then(|| next.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use connection_iroh::RelayMode;
    use protocol::client::roundhouse_link::{PublicAddressStanding, RoundhouseLinkClient};
    use protocol::client::switches::{HubSwitchesClient, SetOutcome, Switch};
    use tokio::runtime::Handle;

    use crate::hub::tests::hub_in;

    #[tokio::test]
    async fn only_a_hub_on_roundhouses_relays_can_turn_on_a_public_address() {
        for (relays, set, on) in
            [(None, SetOutcome::Unavailable, None), (Some(RelayMode::Disabled), SetOutcome::Applied, Some(true))]
        {
            let dir = tempfile::tempdir().unwrap();
            let hub = Arc::new(Arc::into_inner(hub_in(dir.path())).unwrap().reached_through(relays, None));
            let link = hub.seven_for_test("phone", Handle::current());
            let switches = HubSwitchesClient::new(link.clone());

            assert_eq!(switches.set(Switch::PublicAddress, true).await.unwrap(), set);

            assert_eq!(switches.current().snapshot().await.unwrap().public_address_on, on);
            assert_eq!(*hub.public_address.setting().borrow(), on.is_some());
            let api = RoundhouseLinkClient::new(link);
            assert_eq!(api.public_address().snapshot().await.unwrap().standing, PublicAddressStanding::Off);
            api.try_public_address().await.unwrap();
            waiting::task::for_signal("the hub to be told to try", hub.public_address.asked_again()).await;
        }
    }
}
