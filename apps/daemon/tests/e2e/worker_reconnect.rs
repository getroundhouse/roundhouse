//! The worker is a child process. A fresh hub reopens the store on the same machine.

#![cfg(test)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use hub::{Hub, WorkerLinkV7};
use hub_endpoint::{HubEndpoint, address_file};
use protocol::client::ErrorCode;
use protocol::dialing::{HubAddress, WorkerTicket};
use protocol::model::{InstanceId, ProviderName};
use protocol::provider::machines::GithubCredentials;
use protocol::worker::connection::StopOutcome;
use tokio::process::Child;
use tokio::time::timeout;
use worker::Timers;

use crate::worker_seven::{BUILD, WITHIN, listen};

// Keep the identity but omit the saved port so the test need not wait out the hub's retry timer.
pub(super) async fn rebind(dir: &Path) -> HubEndpoint {
    let file = dir.join("hub.key");
    let mut kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    kept["port"] = serde_json::Value::Null;
    std::fs::write(file, kept.to_string()).unwrap();
    listen(dir).await
}

async fn open_hub(dir: &Path) -> Arc<Hub> {
    let store = hub::store::Store::open(&dir.join("hub.db"), &dir.join("backups")).unwrap();
    test_hub::hub_on_store(store).await.unwrap()
}

async fn hub_with_instance(dir: &Path, provider: &str) -> (Arc<Hub>, InstanceId) {
    let hub = open_hub(dir).await;
    let instance = InstanceId::from("alder");
    hub.store().instance_creating(&instance, &provider.into()).unwrap();
    hub.store().instance_made(&instance).unwrap();
    (hub, instance)
}

async fn process_link(hub: &Arc<Hub>, listener: &HubEndpoint) -> (String, WorkerLinkV7) {
    let (key, link) = timeout(WITHIN, async {
        loop {
            // A worker can abandon a slow handshake just as the hub accepts it.
            let Ok(wire) = listener.accept().await.unwrap().await else { continue };
            match hub.admit_worker_v7(wire.clone()).await {
                Err(e) if e.code == ErrorCode::Worker && wire.close_reason().is_some() => {}
                admitted => break (connection_iroh::remote_key(&wire), admitted.unwrap().expect("worker refused")),
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(link.build().await.unwrap(), BUILD.version());
    (key, link)
}

async fn exited(mut worker: Child) {
    let status = timeout(WITHIN, worker.wait()).await.unwrap().unwrap();
    assert!(status.success(), "{status}");
}

async fn worker_process(dir: &Path, hub: &Hub, listener: &HubEndpoint, instance: &InstanceId, timers: Timers) -> Child {
    let ticket = hub.worker_ticket_v7(instance, listener.address().await.unwrap()).await.unwrap();
    launch(dir, &ticket, timers)
}

fn launch(dir: &Path, ticket: &WorkerTicket, timers: Timers) -> Child {
    let (name, value) = timers.env();
    tokio::process::Command::from(crate::dialing::worker_command(dir, ticket))
        .arg("--hub-address-file")
        .arg(dir.join("address"))
        .env(protocol::testing::ENV_TEST_WORKER_PROTOCOL, "7")
        .env(protocol::testing::ENV_TEST_BUILD, BUILD.version())
        .env(name, value)
        .kill_on_drop(true)
        .spawn()
        .unwrap()
}

#[tokio::test]
async fn a_worker_refuses_machine_credentials_on_redial_and_keeps_its_supplied_source() {
    let temp = process::testing::tmp_dir("worker-credentials-");
    let dir = temp.path();
    let listener = listen(dir).await;
    let (hub, instance) = hub_with_instance(dir, "remote").await;
    let ticket = hub.worker_ticket_v7(&instance, listener.address().await.unwrap()).await.unwrap();

    // Two stores disagree about the provider for the same ticket. Each redeems it once.
    // Both stores then readmit the worker by its registered key.
    let other = process::testing::tmp_dir("worker-local-");
    let (local, id) = hub_with_instance(other.path(), ProviderName::LOCAL).await;
    assert_eq!(id, instance);
    assert!(local.store().instance_ticket(&id, &ticket.read().unwrap().secret).unwrap());

    let child = launch(dir, &ticket, Timers::FOR_TESTS);
    let (key, first) = process_link(&hub, &listener).await;
    assert_eq!(first.bind_github().await, Ok(GithubCredentials::Supplied));
    drop(first);

    for (owner, expected) in [
        (&local, Err(rrpc::Error::Unauthorized)),
        (&local, Err(rrpc::Error::Unauthorized)),
        (&hub, Ok(GithubCredentials::Supplied)),
    ] {
        let (again, link) = process_link(owner, &listener).await;
        assert_eq!(again, key);
        assert_eq!(link.bind_github().await, expected);
    }

    let (again, last) = process_link(&local, &listener).await;
    assert_eq!(again, key);
    assert_eq!(last.bind_github().await, Err(rrpc::Error::Unauthorized));
    assert_eq!(last.shutdown().await, Ok(StopOutcome::Stopping));
    exited(child).await;
    listener.close().await;
}

#[tokio::test]
async fn a_worker_keeps_its_claim_and_key_when_its_hub_reopens_on_another_port() {
    let temp = process::testing::tmp_dir("worker-restart-");
    let dir = temp.path();
    let (hub, instance) = hub_with_instance(dir, ProviderName::LOCAL).await;
    let first = listen(dir).await;
    let child = worker_process(dir, &hub, &first, &instance, Timers::FOR_TESTS).await;
    let (key, link) = process_link(&hub, &first).await;
    assert_eq!(link.bind_github().await, Ok(GithubCredentials::Machine));
    let record = process::ProcessRecord::read(&dir.join("instance").join(protocol::paths::WORKER_RECORD_FILE)).unwrap();
    assert_eq!(child.id(), Some(record.pid));

    // Bind while the saved port is taken. Give the worker the new location with the wrong key first.
    let next = rebind(dir).await;
    let address = next.address().await.unwrap();
    assert_ne!(first.address().await.unwrap().direct, address.direct);
    let file = dir.join("address");
    address_file::write(&file, &HubAddress { key: key.clone(), ..address.clone() }).unwrap();
    first.close().await;
    assert_eq!(timeout(WITHIN, link.closed()).await.unwrap(), rrpc::Error::Disconnected);
    let previous = Arc::downgrade(&hub);
    drop((link, hub, first));
    waiting::task::until(WITHIN, "the worker to reject a different hub", || {
        std::fs::read_to_string(dir.join("worker.log")).unwrap().contains("hub.address_of_another")
    })
    .await;
    let lock = std::fs::File::open(dir.join("instance").join(protocol::paths::WORKER_LOCK_FILE)).unwrap();
    assert!(matches!(lock.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock)));

    assert!(previous.upgrade().is_none(), "the first hub must be gone before the database reopens");
    let restarted = open_hub(dir).await;
    address_file::write(&file, &address).unwrap();
    let (again, recovered) = process_link(&restarted, &next).await;
    assert_eq!(again, key);
    assert_eq!(recovered.instance(), &instance);
    assert_eq!(recovered.bind_github().await, Ok(GithubCredentials::Machine));
    assert!(record.is_running());
    assert_eq!(recovered.shutdown().await, Ok(StopOutcome::Stopping));
    exited(child).await;
    lock.try_lock_shared().unwrap();
    next.close().await;
}

#[tokio::test]
async fn a_worker_exits_after_its_limit_without_a_hub_and_a_stale_stop_cannot_end_its_replacement() {
    let temp = process::testing::tmp_dir("worker-exit-");
    let dir = temp.path();
    let (hub, instance) = hub_with_instance(dir, ProviderName::LOCAL).await;
    let first = listen(dir).await;
    let short = Timers { without_a_hub: Duration::from_millis(500), ..Timers::FOR_TESTS };
    let worker = worker_process(dir, &hub, &first, &instance, short).await;
    let (key, stale) = process_link(&hub, &first).await;

    first.close().await;
    drop(first);
    exited(worker).await;
    assert!(std::fs::read_to_string(dir.join("worker.log")).unwrap().contains("hub.none_reached"));

    let next = rebind(dir).await;
    let replacement = worker_process(dir, &hub, &next, &instance, Timers::FOR_TESTS).await;
    let (other, current) = process_link(&hub, &next).await;
    assert_ne!(key, other);
    assert_eq!(stale.shutdown().await, Err(rrpc::Error::Unauthorized));
    assert_eq!(current.build().await.unwrap(), BUILD.version());
    assert_eq!(current.shutdown().await, Ok(StopOutcome::Stopping));
    exited(replacement).await;
    next.close().await;
}
