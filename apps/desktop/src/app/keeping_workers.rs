//! Tells the update the oldest worker protocol the hub runs, so the update crosses one break in the worker protocol at
//! a time, as `docs/principles/versions.md` says. The oldest can only rise, so the app reads the status again whenever
//! fewer workspaces are on a worker of another build, and once an hour while the hub runs older workers.
//! *Unconfirmed:* when it reads the status again.

use protocol::client::admin;
use std::time::Duration;

use client_core::records::{Snapshot, WorkerBuild};
use gpui_kit::{Context, Task};
use protocol::client::HubStatus;
use protocol::model::Workspace;

use super::{AppView, hub_source};

const READ_AGAIN_AFTER: Duration = Duration::from_hours(1);

#[derive(Default)]
pub(super) struct KeepingWorkers {
    moving: WorkersMoving,
    reading: Option<Task<()>>,
}

impl AppView {
    /// A paired hub says none as the app connects, since its workers are another computer's, which this app's update
    /// doesn't restart.
    pub(super) fn keep_workers_of(&mut self, status: &HubStatus, cx: &mut Context<Self>) {
        self.keeping.moving.seen(on_other_builds(&self.records));
        let heard =
            crate::updates::Heard { workers: hub_source::workers_to_keep(status), hub: status.hub_version.clone() };
        crate::updates::keep(heard, cx);
        self.keeping.reading = hub_source::runs_older_workers(status).then(|| read_status_after(READ_AGAIN_AFTER, cx));
    }

    pub(super) fn keep_workers_as_they_move(&mut self, cx: &mut Context<Self>) {
        if self.hub.remote.is_none() && self.keeping.moving.moved(on_other_builds(&self.records)) {
            self.keeping.reading = Some(read_status_after(Duration::ZERO, cx));
        }
    }
}

fn read_status_after(wait: Duration, cx: &mut Context<AppView>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(wait).await;
        let asked = this.update(cx, |this, _| this.is_connected().then(|| this.linked.ask(admin::HubStatus)));
        let Ok(Some(reading)) = asked else { return };
        // A hub that doesn't answer is going, and the app reads the next one's status as it connects to it.
        let Ok(status) = reading.recv().await else { return };
        let _ = this.update(cx, |this, cx| this.keep_workers_of(&status, cx));
    })
}

#[derive(Default)]
struct WorkersMoving(usize);

impl WorkersMoving {
    fn seen(&mut self, on_other_builds: usize) {
        self.0 = on_other_builds;
    }

    fn moved(&mut self, on_other_builds: usize) -> bool {
        let moved = on_other_builds < self.0;
        self.0 = on_other_builds;
        moved
    }
}

fn on_other_builds(records: &Snapshot) -> usize {
    let other = |workspace: &&Workspace| matches!(records.worker_build(workspace), WorkerBuild::Other(_));
    records.workspaces().iter().filter(other).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fewer_workspaces_on_another_build_than_last_said_is_a_move() {
        let mut moving = WorkersMoving::default();
        moving.seen(3);

        assert!(!moving.moved(3), "the same");
        assert!(!moving.moved(4), "one more, such as a workspace the hub carried on with");
        assert!(moving.moved(2));
        assert!(!moving.moved(2), "counted once");
        moving.seen(5);
        assert!(moving.moved(4), "from what the status read last");
    }
}
