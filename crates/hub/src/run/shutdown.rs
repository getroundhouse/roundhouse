use std::sync::Arc;

use hub_public::PublicEntrance;
use tokio::task::{JoinHandle, JoinSet};
use tracing::info;

use super::startup::{Ended, HubLock};
use crate::hub::Hub;
use crate::incoming::Endpoints;
use crate::terminate::Terminate;

pub(super) struct Serving {
    pub(super) accept: JoinHandle<()>,
    pub(super) tasks: JoinSet<()>,
    pub(super) public_entrance: PublicEntrance,
    pub(super) github_logins: Option<JoinHandle<()>>,
    pub(super) awake: Option<JoinHandle<()>>,
}

pub(super) async fn shut_down(
    hub: &Arc<Hub>,
    endpoints: &Endpoints,
    lock: HubLock,
    mut serving: Serving,
    signalled: bool,
) -> Ended {
    hub.drain_client_commands().await;
    serving.accept.abort();
    serving.tasks.abort_all();
    hub.stop_jobs();
    // Before the lock goes, so what a renewal under way is given is written before the next hub can start.
    tokio::join!(
        hub.stop_preflight_workers(),
        hub.browser.stop(),
        serving.public_entrance.close(),
        stop_github_logins(hub, serving.github_logins),
        hub.stop_renewing_plans(),
        hub.stop_renewing_tool_sign_ins()
    );
    let ended = end_workers(hub, endpoints, signalled).await;
    hub.shut_down_providers().await;
    if let Some(awake) = serving.awake {
        awake.abort();
    }
    let_go(hub, lock).await;
    info!(name: "hub.stopped", "Hub stopped");
    ended
}

/// Lets go of the hub's lock once every observation the hub changed is written to the cache file, so the next hub,
/// which can take the lock at once, starts with them all.
pub(super) async fn let_go(hub: &Hub, lock: HubLock) {
    hub.observations_written().await;
    drop(lock);
}

/// Stops them, with their agents, unless it was asked to restart and no signal asked it to go.
async fn end_workers(hub: &Arc<Hub>, endpoints: &Endpoints, signalled: bool) -> Ended {
    let ended = if hub.restarting() && !signalled {
        hub.leave_workers().await;
        Ended::Restarting
    } else {
        hub.stop_all_workers().await;
        Ended::Stopped
    };
    // Once they've been left or stopped, so a worker left for the next hub dials that one.
    endpoints.close().await;
    ended
}

async fn stop_github_logins(hub: &Hub, watching: Option<JoinHandle<()>>) {
    if let Some(watching) = watching {
        hub.stop_checking_github_logins(watching).await;
    }
}

/// Whoever sends a signal, such as systemd, can't say whether another hub is coming, so a signal stops the agents,
/// even once the hub was asked to restart. *Unconfirmed:* that a signal stops them.
pub(super) async fn asked_to_go(hub: &Hub, terminate: &mut Terminate, stops_with: impl Future<Output = ()>) -> bool {
    tokio::select! {
        () = hub.shutdown.notified() => {
            info!(name: "hub.shutdown_requested", "Shutdown requested");
            false
        }
        _ = tokio::signal::ctrl_c() => {
            info!(name: "hub.interrupted", "Interrupted");
            true
        }
        () = terminate.asked() => {
            info!(name: "hub.terminated", "Terminated");
            true
        }
        () = stops_with => {
            info!(name: "hub.stops_with_gone", "What this hub stops with has gone");
            true
        }
    }
}
