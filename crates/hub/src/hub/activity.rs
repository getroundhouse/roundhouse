//! The build and activity a connected client can display. A stop always checks the hub itself.

use std::sync::{Arc, Weak};
use std::time::Duration;

use protocol::client::hub::HubStatus;
use protocol::model::Rev;
use tokio::sync::watch;
use tokio::time::{Instant, MissedTickBehavior, interval_at};

use super::Hub;

// Requests can start and finish faster than a person can read them. Sample all the counters
// together once a second while anyone watches, and on demand for each new reader.
const EVERY: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Activity {
    latest: Option<HubStatus>,
    watching: Option<watch::Sender<HubStatus>>,
}

impl Activity {
    fn read(&mut self, hub: &Hub) -> HubStatus {
        let mut current = HubStatus {
            through: self.latest.as_ref().map_or(Rev::default(), |last| last.through),
            reading: hub.status(),
        };
        if self.latest.as_ref() != Some(&current) {
            current.through = Rev::new(current.through.get() + 1);
            self.latest = Some(current.clone());
            if let Some(watching) = &self.watching {
                watching.send_replace(current.clone());
            }
        }
        current
    }
}

impl Hub {
    pub(crate) fn activity(&self) -> HubStatus {
        self.activity.lock().read(self)
    }

    pub(crate) fn watch_activity(self: &Arc<Self>) -> watch::Receiver<HubStatus> {
        let mut activity = self.activity.lock();
        let initial = activity.read(self);
        if let Some(watching) = &activity.watching {
            return watching.subscribe();
        }
        let (watching, receiver) = watch::channel(initial);
        activity.watching = Some(watching.clone());
        tokio::spawn(sample(Arc::downgrade(self), watching));
        receiver
    }
}

async fn sample(hub: Weak<Hub>, watching: watch::Sender<HubStatus>) {
    let mut ticks = interval_at(Instant::now() + EVERY, EVERY);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            () = watching.closed() => {}
            _ = ticks.tick() => {}
        }
        let Some(hub) = hub.upgrade() else { return };
        let mut activity = hub.activity.lock();
        // A new reader can have arrived since closed() woke us.
        if watching.is_closed() {
            activity.watching = None;
            return;
        }
        activity.read(&hub);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tokio::time::timeout;

    use super::EVERY;
    use crate::hub::tests::hub_in;
    use crate::lifecycle::Input;

    #[tokio::test(start_paused = true)]
    async fn readers_share_setup_changes_and_a_new_watch_starts_fresh() {
        let dir = tempfile::tempdir().unwrap();
        let mut hub = hub_in(dir.path());
        let local = Arc::get_mut(&mut hub).unwrap();
        local.build = protocol::Build::from_stamp(Some("test"), Some("42"));
        local.start = protocol::client::HubStart::OnDemand;
        let before = hub.activity();
        assert_eq!(before.reading, hub.status());
        assert_eq!(before.reading.hub_version, "test");
        assert_eq!(before.reading.build_number, Some(42));
        assert_eq!(before.reading.running_setups, 0);
        assert!(before.reading.on_demand && before.reading.keeps_workers);
        assert_eq!(before.reading.oldest_running_worker_protocol, Some(protocol::worker::WORKER_PROTOCOL_VERSION));
        assert!(hub.activity.lock().watching.is_none());

        let mut phone = hub.watch_activity();
        let mut desktop = hub.watch_activity();
        assert!(phone.same_channel(&desktop));
        assert_eq!(*phone.borrow_and_update(), before);
        assert!(!desktop.has_changed().unwrap());

        let workspace = hub.workspace_lifecycle(&"w".into()).await.unwrap();
        let started = workspace.apply(Input::StartSetup).await.unwrap().unwrap();
        let attempt = started.view.setup_attempt().unwrap();
        timeout(EVERY * 2, phone.changed()).await.unwrap().unwrap();
        let running = phone.borrow_and_update().clone();
        assert_eq!(running.reading.running_setups, 1);
        assert_eq!(running.reading.oldest_running_worker_protocol, before.reading.oldest_running_worker_protocol);
        assert!(running.through > before.through);
        assert_eq!(*desktop.borrow_and_update(), running);
        drop(phone);

        tokio::time::advance(EVERY * 2).await;
        assert!(!desktop.has_changed().unwrap());
        drop(desktop);
        waiting::task::until(EVERY, "the sampler kept running", || hub.activity.lock().watching.is_none()).await;
        workspace.apply(Input::SetupEnded(attempt, Some(0))).await.unwrap().unwrap();
        let mut again = hub.watch_activity();
        let fresh = again.borrow_and_update().clone();
        assert_eq!(fresh.reading.running_setups, 0);
        assert!(fresh.through > running.through);
        workspace.apply(Input::StartSetup).await.unwrap().unwrap();
        timeout(EVERY * 2, again.changed()).await.unwrap().unwrap();
        assert_eq!(again.borrow().reading.running_setups, 1);
    }
}
