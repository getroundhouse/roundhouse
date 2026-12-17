use protocol::client::connection::{Activity, ActivityOutcome, Connection};
use rrpc::{Context, Error, HandlerResult};

use super::rpc::Service;
use crate::hub::Counted;

impl Connection for Service {
    fn set_activity(&self, cx: Context, activity: Activity) -> impl Future<Output = HandlerResult<ActivityOutcome>> {
        let _count = Counted::request(&self.hub);
        std::future::ready(if self.access.authorize().is_err() {
            Err(Error::Unauthorized)
        } else if self.activity.set(activity == Activity::InUse) {
            cx.reply(ActivityOutcome::Applied)
        } else {
            Err(Error::Disconnected)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use protocol::client::v7::ClientToHub;
    use rrpc_runtime::Limits;
    use tokio::sync::watch;

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::incoming::ClientAccess;
    use crate::server::tests::WAIT;

    #[tokio::test]
    async fn a_late_report_cannot_revive_a_retired_connection_or_clear_its_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let first = hub.updates.clients.connection();
        let (revoke, revoked) = watch::channel(false);
        let service = Service {
            hub: hub.clone(),
            access: ClientAccess { key: "phone".into(), revoked },
            limits: Limits::default(),
            activity: first.reports.clone(),
            paired: None,
        };
        let method = ClientToHub::spec().method("Connection.set_activity").unwrap();
        let report = async |value| {
            let cx = Context::incoming(method, Instant::now() + WAIT, None, &[], None, false).unwrap();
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
