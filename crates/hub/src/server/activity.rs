use protocol::client::connection::{Activity, ActivityOutcome, Connection};
use rrpc::{Context, Error, HandlerResult};

use super::rpc::Service;
use crate::hub::Counted;

impl Connection for Service {
    #[cfg_attr(
        not(feature = "testing"),
        expect(clippy::unused_async_trait_impl, reason = "only tests pause an activity report before applying it")
    )]
    async fn set_activity(&self, cx: Context, activity: Activity) -> HandlerResult<ActivityOutcome> {
        let _count = Counted::request(&self.hub);
        if self.access.authorize().is_err() {
            return Err(Error::Unauthorized);
        }
        // Keeps the real rRPC ordered command ticket open before applying so tests see cancellations.
        #[cfg(feature = "testing")]
        self.wait_reply("Connection.set_activity").await;
        if self.activity.set(activity == Activity::InUse) {
            cx.reply(ActivityOutcome::Applied)
        } else {
            Err(Error::Disconnected)
        }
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
    async fn a_late_report_cannot_revive_a_retired_connection_or_clear_its_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let first = hub.updates.clients.connection();
        let (service, revoke) = revocable_service(hub.clone(), &first);
        let method = ClientToHub::spec().method("Connection.set_activity").unwrap();
        let report = async |value| {
            let cx = Context::incoming(method, Instant::now() + WAIT, None, false).unwrap();
            service.set_activity(cx, value).await
        };
        let lost = report(Activity::Idle).await.unwrap();
        drop(lost);
        assert!(hub.updates.clients.none());
        let late = report(Activity::InUse);
        drop(first);
        assert_eq!(late.await.err(), Some(Error::Disconnected));
        assert!(hub.updates.clients.none());

        let replacement = hub.updates.clients.connection();
        assert_eq!(report(Activity::Idle).await.err(), Some(Error::Disconnected));
        assert!(!hub.updates.clients.none());
        drop(replacement);
        revoke.send_replace(true);
        assert_eq!(report(Activity::InUse).await.err(), Some(Error::Unauthorized));
        assert!(hub.updates.clients.none());
    }
}
