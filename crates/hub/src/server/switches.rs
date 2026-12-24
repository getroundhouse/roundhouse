use protocol::client::switches::{HubSwitches, SetOutcome, Switch, Switches};
use rrpc::{Context, Error, Feed, HandlerResult, Result};

use super::lists::{List, failure};
use super::rpc::Service;
use crate::hub::Hub;
use crate::store::Scan;

impl HubSwitches for Service {
    async fn current(&self, cx: Context) -> Result<Feed<Switches, Switches>> {
        self.list(cx, self.hub.switch_changes.subscribe()).await
    }

    async fn set(&self, cx: Context, setting: Switch, on: bool) -> HandlerResult<SetOutcome> {
        #[cfg(feature = "testing")]
        self.wait_reply("HubSwitches.set").await;
        let outcome = self
            .hub
            .set_switch(self.access.clone(), cx.deadline(), setting, on)
            .await
            .map_err(|e| failure(e.code))?
            .ok_or(Error::Timeout)?;
        cx.reply(outcome)
    }
}

impl List for Switches {
    type Change = Self;

    async fn read(hub: &Hub, scan: Scan) -> Result<(Self, Option<i64>)> {
        hub.switches(scan).await.map(|value| (value, None)).map_err(|e| failure(e.code))
    }

    fn through(&self) -> u64 {
        self.through.get()
    }

    fn changes(&self, next: &Self) -> Option<Self> {
        (self != next).then_some(*next)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Instant;

    use protocol::client::HubNotice;
    use protocol::client::switches::HubSwitchesClient;
    use protocol::client::v7::ClientToHub;
    use rrpc::Update;
    use tokio::sync::watch;
    use tokio::time::timeout;

    use super::*;
    use crate::hub::tests::{hub_in, hub_running_no_browser};
    use crate::server::tests::{WAIT, pause_edit, revocable_service};

    fn client(hub: &Arc<Hub>) -> HubSwitchesClient {
        HubSwitchesClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()))
    }

    #[tokio::test]
    async fn a_switch_watch_never_confuses_hidden_with_off() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_running_no_browser(dir.path());
        hub.store().change_hub_settings(&Switch::Browser.change(true)).unwrap();
        let api = client(&hub);
        let before = hub.store().hub_settings().unwrap();
        let mut watch = api.current().watch().await.unwrap();
        assert!(watch.initial.keep_awake);
        assert!(!hub.status().keeping_awake);
        assert_eq!((watch.initial.browser_on, watch.initial.auto_update), (None, None));
        assert_eq!(watch.initial.computer_on, Some(false));
        assert_eq!(watch.initial.codex_apps_on, Some(false));

        for hidden in [Switch::Browser, Switch::AutomaticUpdates] {
            for on in [false, true] {
                let answer = api.set(hidden, on).await.unwrap();
                assert_eq!(answer, SetOutcome::Unavailable);
            }
        }
        assert_eq!(before, hub.store().hub_settings().unwrap());
        let mut notices = hub.subscribe_feed();
        let reply = api.set(Switch::Computer, true).await.unwrap();
        let notice = timeout(WAIT, notices.recv()).await.unwrap().unwrap();
        let HubNotice::HubSettings(seen) = notice.as_ref() else { panic!() };
        assert_eq!(reply, SetOutcome::Applied);
        assert!(hub.computer_on());
        let Update::Value(value) = timeout(WAIT, watch.next()).await.unwrap().unwrap() else { panic!() };
        assert_eq!(value, Switches::from(seen));
        assert_eq!(value.computer_on, Some(true));
        assert_eq!(value.browser_on, None);

        assert_eq!(api.set(Switch::KeepAwake, false).await, Ok(SetOutcome::Applied));
        let Update::Value(value) = timeout(WAIT, watch.next()).await.unwrap().unwrap() else { panic!() };
        assert!(value.through > seen.rev);
        assert!(!value.keep_awake);
        let same = api.set(Switch::KeepAwake, false).await.unwrap();
        assert_eq!(same, SetOutcome::Applied);
        assert_eq!(hub.store().hub_settings().unwrap().rev, value.through);
        let repeated = api.current().at_least(value.through.get()).snapshot().await.unwrap();
        assert_eq!(value.changes(&repeated), None);
        assert_eq!(api.set(Switch::Computer, false).await, Ok(SetOutcome::Applied));
        let Update::Value(next) = timeout(WAIT, watch.next()).await.unwrap().unwrap() else { panic!() };
        assert_eq!(next.computer_on, Some(false));
        assert!(next.through > value.through);
    }

    #[tokio::test]
    async fn failure_to_save_the_switch_rolls_back_the_edit_and_its_effects() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let api = client(&hub);
        let before = hub.store().hub_settings().unwrap();
        let changes = hub.switch_changes.subscribe();
        let mut notices = hub.subscribe_feed();
        hub.store()
            .holding_writes()
            .execute_batch(
                "CREATE TEMP TRIGGER fail BEFORE UPDATE ON hub_settings BEGIN SELECT RAISE(ABORT, 'full'); END",
            )
            .unwrap();
        assert_eq!(api.set(Switch::Computer, true).await, Err(Error::Internal));
        assert_eq!(hub.store().hub_settings().unwrap(), before);
        assert!(!hub.computer_on());
        assert!(!changes.has_changed().unwrap());
        assert!(notices.try_recv().is_err());
        hub.store().holding_writes().execute_batch("DROP TRIGGER fail").unwrap();
        assert_eq!(api.set(Switch::Computer, true).await, Ok(SetOutcome::Applied));
        assert!(hub.computer_on());
    }

    fn service(hub: &Arc<Hub>) -> (Service, watch::Sender<bool>) {
        revocable_service(hub.clone(), &hub.updates.clients.connection())
    }

    fn context(deadline: Instant) -> Context {
        let method = ClientToHub::spec().method("HubSwitches.set").unwrap();
        Context::incoming(method, deadline, None, false).unwrap()
    }

    async fn set(service: &Service, cx: Context) -> Result<SetOutcome> {
        service.set(cx, Switch::Computer, true).await?.into_reply()
    }

    #[tokio::test]
    async fn losing_access_in_the_writer_queue_prevents_the_edit() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let (active, _registered) = service(&hub);
        let before = hub.store().hub_settings().unwrap();
        let edit = context(Instant::now() + WAIT);
        assert_eq!(set(&active, context(Instant::now())).await, Err(Error::Timeout));
        for revoke in [false, true] {
            let (caller, registration) = service(&hub);
            let mut call = std::pin::pin!(set(&caller, edit.clone()));
            {
                let _writer = hub.store().holding_writes();
                assert!(call.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
                if revoke {
                    registration.send_replace(true);
                }
                drop(registration);
            }
            let error = if revoke { Error::Unauthorized } else { Error::Unavailable };
            assert_eq!(timeout(WAIT, call).await.unwrap(), Err(error));
            assert_eq!(hub.store().hub_settings().unwrap(), before);
            assert!(!hub.computer_on());
        }
        let (caller, revoked) = service(&hub);
        assert_eq!(set(&active, edit.clone()).await, Ok(SetOutcome::Applied));
        revoked.send_replace(true);
        assert_eq!(set(&caller, edit).await, Err(Error::Unauthorized));
        let method = ClientToHub::spec().method("HubSwitches.current").unwrap();
        let cx = Context::incoming(method, Instant::now() + WAIT, None, false).unwrap();
        assert_eq!(caller.current(cx).await.err(), Some(Error::Unauthorized));
    }

    #[tokio::test]
    async fn an_admitted_edit_applies_and_publishes_even_after_revocation_and_a_dropped_caller() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let (entered, release) = pause_edit(&hub, "computer_on ON hub_settings WHEN NEW.computer_on = 1");
        let mut feed = hub.subscribe_feed();
        let mut changes = hub.switch_changes.subscribe();
        let (caller, revoke) = service(&hub);
        let edit = context(Instant::now() + WAIT);

        let call = tokio::spawn(async move { set(&caller, edit).await });
        timeout(WAIT, entered.notified()).await.unwrap();
        revoke.send_replace(true);
        call.abort();
        assert!(call.await.unwrap_err().is_cancelled());
        assert_eq!(hub.status().requests, 1);
        release.send(()).unwrap();

        timeout(WAIT, changes.changed()).await.unwrap().unwrap();
        assert!(hub.computer_on());
        let notice = timeout(WAIT, feed.recv()).await.unwrap().unwrap();
        let HubNotice::HubSettings(saved) = notice.as_ref() else { panic!() };
        assert_eq!(saved.computer_on, Some(true));
        hub.hub_configure(Switch::Computer.change(false)).await.unwrap();
    }
}
