use protocol::client::switches::{HubSwitches, SetOutcome, Switch, Switches};
use rrpc::{Context, Error, Feed, HandlerResult, Result};

use super::lists::{List, failure};
use super::rpc::Service;
use crate::hub::Hub;
use crate::incoming::ClientAccess;
use crate::store::SavedSwitch;

impl HubSwitches for Service {
    async fn current(&self, cx: Context) -> Result<Feed<Switches, Switches>> {
        self.list(cx, self.hub.switch_changes.subscribe()).await
    }

    async fn set(&self, cx: Context, setting: Switch, on: bool) -> HandlerResult<SetOutcome> {
        let saved = self
            .hub
            .set_switch(self.access.clone(), cx.operation()?, cx.deadline(), setting, on)
            .await
            .map_err(|e| failure(e.code))?
            .ok_or(Error::Timeout)?;
        match saved {
            SavedSwitch::Saved(rev) => cx.committed(SetOutcome::Saved, rev.get()),
            SavedSwitch::Unchanged(rev) => cx.committed(SetOutcome::Unchanged, rev.get()),
            SavedSwitch::Unavailable => cx.reply(SetOutcome::Unavailable),
        }
    }
}

impl List for Switches {
    type Change = Self;

    async fn read(hub: &Hub, access: &ClientAccess) -> Result<(Self, Option<i64>)> {
        hub.switches(access).await.map(|value| (value, None)).map_err(|e| failure(e.code))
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
    use std::time::{Instant, SystemTime};

    use protocol::client::HubNotice;
    use protocol::client::switches::HubSwitchesClient;
    use protocol::client::v7::ClientToHub;
    use protocol::model::HubSettingsChange;
    use rrpc::{OperationId, Reply, Update};
    use rusqlite::functions::FunctionFlags;
    use tokio::sync::{Notify, watch};
    use tokio::time::timeout;

    use super::*;
    use crate::UpdateFeed;
    use crate::hub::tests::{hub_in, hub_in_again, hub_running_no_browser};
    use crate::server::tests::{WAIT, revocable_service};

    fn client(hub: &Arc<Hub>) -> HubSwitchesClient {
        HubSwitchesClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()))
    }

    #[tokio::test]
    async fn a_switch_watch_follows_both_protocols_and_never_confuses_hidden_with_off() {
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

        for hidden in [Switch::Browser, Switch::AutomaticUpdates] {
            for on in [false, true] {
                let answer = api.set(hidden, on).with_reply().await.unwrap();
                assert_eq!(answer, Reply::new(SetOutcome::Unavailable));
            }
        }
        assert_eq!(before, hub.store().hub_settings().unwrap());
        let mut legacy = hub.subscribe_feed();
        let reply = api.set(Switch::Computer, true).with_reply().await.unwrap();
        let notice = timeout(WAIT, legacy.recv()).await.unwrap().unwrap();
        let HubNotice::HubSettings(seen) = notice.as_ref() else { panic!() };
        assert_eq!(reply, Reply::committed(SetOutcome::Saved, seen.rev.get()));
        assert!(hub.computer_on());
        let Update::Value(value) = timeout(WAIT, watch.next()).await.unwrap().unwrap() else { panic!() };
        assert_eq!(value, Switches::from(seen));
        assert_eq!(value.computer_on, Some(true));
        assert_eq!(value.browser_on, None);

        let patch =
            HubSettingsChange { keep_awake: Some(false), allow_asked_in_full_access: Some(true), ..Default::default() };
        let saved = hub.hub_configure(patch).await.unwrap();
        let Update::Value(value) = timeout(WAIT, watch.next()).await.unwrap().unwrap() else { panic!() };
        assert_eq!(value, Switches::from(&saved));
        assert!(!value.keep_awake);
        assert!(hub.allows_asked_in_full_access());
        let same = api.set(Switch::KeepAwake, false).with_reply().await.unwrap();
        assert_eq!(same, Reply::committed(SetOutcome::Unchanged, saved.rev.get()));
        let repeated = api.current().at_least(saved.rev.get()).snapshot().await.unwrap();
        assert_eq!(value.changes(&repeated), None);
        assert_eq!(api.set(Switch::Computer, false).await, Ok(SetOutcome::Saved));
        let Update::Value(next) = timeout(WAIT, watch.next()).await.unwrap().unwrap() else { panic!() };
        assert_eq!(next.computer_on, Some(false));
        assert!(next.through > saved.rev);
    }

    #[tokio::test]
    async fn failure_to_save_the_receipt_rolls_back_the_edit_and_its_effects() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let api = client(&hub);
        let edit = api.prepare_set(Switch::Computer, true).unwrap();
        let before = hub.store().hub_settings().unwrap();
        let changes = hub.switch_changes.subscribe();
        let mut notices = hub.subscribe_feed();
        hub.store()
            .holding_writes()
            .execute_batch(
                "CREATE TEMP TRIGGER fail BEFORE INSERT ON rpc_operations BEGIN SELECT RAISE(ABORT, 'full'); END",
            )
            .unwrap();
        assert_eq!(edit.send_on(&api).await, Err(Error::Internal));
        assert_eq!(hub.store().hub_settings().unwrap(), before);
        assert!(!hub.computer_on());
        assert!(!changes.has_changed().unwrap());
        assert!(notices.try_recv().is_err());
        hub.store().holding_writes().execute_batch("DROP TRIGGER fail").unwrap();
        assert_eq!(edit.send_on(&api).await, Ok(SetOutcome::Saved));
        assert!(hub.computer_on());
    }

    #[tokio::test]
    async fn replay_after_a_later_edit_and_restart_returns_the_original_result_without_applying_it() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let api = client(&hub);
        let edit = api.prepare_set(Switch::Computer, true).unwrap();
        let refused = api.prepare_set(Switch::AutomaticUpdates, false).unwrap();
        assert_eq!(refused.send_on(&api).await, Ok(SetOutcome::Unavailable));
        let accepted = edit.send_on(&api).with_reply().await.unwrap();
        assert_eq!(accepted.value, SetOutcome::Saved);
        let off = api.set(Switch::Computer, false).with_reply().await.unwrap();
        assert!(off.revision > accepted.revision);
        drop((api, hub));

        let hub = hub_in_again(dir.path());
        hub.updates.read_from(UpdateFeed::unserved(), "1.0.0", dir.path().to_owned());
        let stored = hub.store().hub_settings().unwrap();
        hub.carry_out(&stored);
        let api = client(&hub);
        let changes = hub.switch_changes.subscribe();
        let mut notices = hub.subscribe_feed();
        assert_eq!(edit.send_on(&api).with_reply().await, Ok(accepted));
        assert_eq!(refused.send_on(&api).await, Ok(SetOutcome::Unavailable));
        for (setting, on) in [(Switch::Computer, false), (Switch::KeepAwake, true)] {
            let conflict = api.prepare_set_with(edit.id().clone(), setting, on).unwrap();
            assert_eq!(conflict.send_on(&api).await, Err(Error::Conflict));
        }
        assert!(!changes.has_changed().unwrap());
        assert!(notices.try_recv().is_err());
        assert!(!hub.computer_on());
        assert_eq!(hub.store().hub_settings().unwrap(), stored);
        assert_eq!(api.current().snapshot().await.unwrap().auto_update, Some(true));
    }

    fn service(hub: &Arc<Hub>) -> (Service, watch::Sender<bool>) {
        revocable_service(hub.clone(), &hub.updates.clients.connection())
    }

    fn context(key: u8, deadline: Instant) -> Context {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap();
        let id = OperationId::new(vec![key], now.as_millis().try_into().unwrap()).unwrap();
        let method = ClientToHub::spec().method("HubSwitches.set").unwrap();
        let input = rrpc::encode((Switch::Computer, true)).unwrap();
        Context::incoming(method, deadline, Some(id), &input, None, false).unwrap()
    }

    async fn set(service: &Service, cx: Context) -> Result<Reply<SetOutcome>> {
        service.set(cx, Switch::Computer, true).await?.into_reply()
    }

    #[tokio::test]
    async fn losing_access_in_the_writer_queue_prevents_the_edit_and_replay() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let (active, _registered) = service(&hub);
        let before = hub.store().hub_settings().unwrap();
        let edit = context(1, Instant::now() + WAIT);
        assert_eq!(set(&active, context(2, Instant::now())).await, Err(Error::Timeout));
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
        assert_eq!(set(&active, edit.clone()).await.unwrap().value, SetOutcome::Saved);
        revoked.send_replace(true);
        assert_eq!(set(&caller, edit).await, Err(Error::Unauthorized));
        assert_eq!(Switches::read(&hub, &caller.access).await, Err(Error::Unauthorized));
    }

    #[tokio::test]
    async fn a_queued_patch_on_six_also_needs_its_original_registration() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let before = hub.store().hub_settings().unwrap();
        for revoke in [false, true] {
            let (caller, registration) = service(&hub);
            let mut call = std::pin::pin!(hub.configure(caller.access, Switch::Computer.change(true)));
            {
                let _writer = hub.store().holding_writes();
                assert!(call.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
                if revoke {
                    registration.send_replace(true);
                }
                drop(registration);
            }
            let error = if revoke { Error::Unauthorized } else { Error::Unavailable };
            assert_eq!(timeout(WAIT, call).await.unwrap().map_err(|e| failure(e.code)), Err(error));
            assert_eq!(hub.store().hub_settings().unwrap(), before);
            assert!(!hub.computer_on());
        }
    }

    #[tokio::test]
    async fn an_admitted_edit_applies_and_publishes_even_after_revocation_and_a_lost_reply() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let entered = Arc::new(Notify::new());
        let paused = entered.clone();
        let (release, resume) = std::sync::mpsc::channel();
        {
            let writer = hub.store().holding_writes();
            writer
                .create_scalar_function("pause", 0, FunctionFlags::SQLITE_INNOCUOUS, move |_| {
                    paused.notify_one();
                    resume.recv_timeout(WAIT).unwrap();
                    Ok(0)
                })
                .unwrap();
            writer
                .execute_batch(
                    "CREATE TEMP TRIGGER pause BEFORE UPDATE OF computer_on ON hub_settings
                WHEN NEW.computer_on = 1 BEGIN SELECT pause(); END",
                )
                .unwrap();
        }
        let mut feed = hub.subscribe_feed();
        let mut changes = hub.switch_changes.subscribe();
        let (caller, revoke) = service(&hub);
        let edit = context(3, Instant::now() + WAIT);
        let pending = edit.clone();
        let call = tokio::spawn(async move { set(&caller, pending).await });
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
        let (replacement, _registered) = service(&hub);
        assert_eq!(set(&replacement, edit).await, Ok(Reply::committed(SetOutcome::Saved, saved.rev.get())));
        assert!(!hub.computer_on());
    }
}
