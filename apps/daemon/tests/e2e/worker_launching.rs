//! The local provider's hold on a real worker from the moment it's launched, before it has claimed its instance.

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use hub_endpoint::{HubEndpoint, LOOPBACK_PORTS, Relays};
use process::ProcessRecord;
use process::testing::WholeEnvironment;
use protocol::dialing::{Ticket, TicketSecret, WorkerTicket};
use protocol::model::InstanceId;
use protocol::paths::{LAUNCHED_RECORD_FILE, WORKER_LOCK_FILE, WORKER_RECORD_FILE, worker_log};
use protocol::testing::ENV_TEST_PROCESS;
use providers::local::{LocalConfig, LocalProvider};
use providers::{Provider as _, ProviderError, WorkerBuilds};

use crate::support::{is_alive, log_events, test_worker};

/// One instance, whose workers dial a hub that never answers.
pub(crate) struct Local {
    dir: tempfile::TempDir,
    provider: LocalProvider,
    id: InstanceId,
    ticket: WorkerTicket,
    _hub: HubEndpoint,
}

impl Local {
    pub(crate) async fn new(worker_exe: impl FnOnce(&Path) -> PathBuf) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let hub =
            HubEndpoint::bind(&dir.path().join("endpoint.json"), Relays::None, LOOPBACK_PORTS, None).await.unwrap();
        let ticket = WorkerTicket::from(&Ticket {
            hub: hub.address().await.unwrap(),
            secret: TicketSecret::from("the-secret".to_string()),
        });
        let mut environment = WholeEnvironment::for_a_test(&dir.path().join("home"));
        environment.set(ENV_TEST_PROCESS, std::process::id().to_string());
        let provider = LocalProvider::new(LocalConfig {
            worker_exe: worker_exe(dir.path()),
            instances_dir: dir.path().join("instances"),
            workspaces_root: dir.path().join("workspaces"),
            clones_dir: dir.path().join("clones"),
            worker_logs_dir: dir.path().join("logs"),
            hub_address_file: None,
        })
        .with_environment(Arc::new(move || {
            let given = environment.given();
            Box::pin(async move { given })
        }));
        let id = InstanceId::from("i");
        provider.create(&id, None, None).await.unwrap();
        Self { dir, provider, id, ticket, _hub: hub }
    }

    pub(crate) async fn start(&self) -> Result<(), ProviderError> {
        self.provider.start(&self.id, &WorkerBuilds::default(), &self.ticket).await
    }

    pub(crate) fn in_instance(&self, file: &str) -> PathBuf {
        self.dir.path().join("instances/i").join(file)
    }

    /// Every worker launched so far, as the launchers' log has them.
    fn launched(&self) -> Vec<u32> {
        let log = worker_log(&self.dir.path().join("logs"), &self.id);
        let pid = |event: serde_json::Value| event["fields"]["pid"].as_u64().unwrap().try_into().unwrap();
        log_events(&log, "worker.detached").into_iter().map(pid).collect()
    }

    pub(crate) async fn claimed(&self) -> ProcessRecord {
        waiting::task::wait_ok(|| {
            let claimed = ProcessRecord::read(&self.in_instance(WORKER_RECORD_FILE)).filter(ProcessRecord::is_running);
            claimed.ok_or("no worker has claimed the instance")
        })
        .await
    }
}

impl Drop for Local {
    /// So a test that fails leaves none.
    fn drop(&mut self) {
        for worker in self.launched().into_iter().filter(|worker| is_alive(*worker)) {
            process::signal_group(worker, process::Signal::Kill);
        }
    }
}

#[tokio::test]
async fn a_worker_ended_as_soon_as_its_started_has_gone_whether_or_not_it_has_claimed_its_instance() {
    let local = Local::new(|_| test_worker().into()).await;
    for (claims, now) in [(false, false), (false, true), (true, false), (true, true)] {
        local.start().await.unwrap();
        if claims {
            local.claimed().await;
        }

        let ended =
            if now { local.provider.kill_worker(&local.id).await } else { local.provider.end_worker(&local.id).await };

        ended.unwrap();
        let worker = *local.launched().last().unwrap();
        assert!(!is_alive(worker), "it outlived its end, claims: {claims}, now: {now}");
    }
}

/// Its launcher has handed it its ticket and is kept from exiting, so the start is dropped with the worker launched.
#[cfg(unix)]
#[tokio::test]
async fn ending_the_worker_of_a_dropped_start_ends_it_and_leaves_its_replacement() {
    let local = Local::new(|dir| {
        let (launcher, handed) = (dir.join("launcher"), dir.join("handed"));
        let script = format!(
            "#!/bin/sh\n'{}' \"$@\" || exit\n[ -e '{handed}' ] && exit\n: > '{handed}'\nwhile [ -e '{handed}' ]; do sleep 0.05; done\n",
            test_worker().display(),
            handed = handed.display(),
        );
        process::testing::write_program(&launcher, script).unwrap();
        launcher
    })
    .await;
    let handed = local.dir.path().join("handed");
    tokio::select! {
        started = local.start() => panic!("its launcher hasn't exited: {started:?}"),
        () = waiting::task::wait("the worker to have its ticket", || handed.exists()) => {}
    }

    local.provider.end_worker(&local.id).await.unwrap();

    let [dropped] = local.launched()[..] else { panic!("one start launches one worker") };
    assert!(!is_alive(dropped), "it outlived its end");
    local.start().await.unwrap();
    let replacement = local.claimed().await;
    assert_eq!(local.launched(), [dropped, replacement.pid]);
    local.provider.end_worker(&local.id).await.unwrap();
    assert!(!replacement.is_running());
}

/// As when its launcher is killed first, it's never given its ticket, so nothing needs to find it.
#[tokio::test]
async fn a_worker_that_cant_be_recorded_gets_no_ticket_and_goes_without_touching_its_instance() {
    let local = Local::new(|_| test_worker().into()).await;
    std::fs::create_dir(local.in_instance(LAUNCHED_RECORD_FILE)).unwrap();

    let started = local.start().await;

    assert!(matches!(started, Err(ProviderError::Io { .. })), "{started:?}");
    let [worker] = local.launched()[..] else { panic!("one start launches one worker") };
    waiting::task::wait("the worker to go by itself", || !is_alive(worker)).await;
    assert!(!local.in_instance(WORKER_LOCK_FILE).exists(), "it took the instance");
}
