use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::Ordering;
use std::time::Duration;

use iroh::{EndpointAddr, RelayMode, SecretKey};
use tokio::sync::watch;

use crate::endpoint::{AcceptOutcome, build_spec};
use crate::{BindSockets, Connection, DialError, DialOptions, Dialer, Endpoint, EndpointSpec};

fn loopback_spec(key: SecretKey, alpns: Vec<Vec<u8>>) -> EndpointSpec {
    EndpointSpec {
        key,
        sockets: BindSockets::Loopback(0),
        relay: RelayMode::Disabled,
        alpns,
        silent_within: None,
        portmapper: false,
    }
}

async fn loopback_server() -> Endpoint {
    Endpoint::bind(build_spec(loopback_spec(SecretKey::generate(), vec![b"p".to_vec()])).unwrap()).await.unwrap()
}

async fn accept_one(server: &Endpoint) -> Connection {
    match server.accept().await {
        AcceptOutcome::Incoming(incoming) => (*incoming).await.unwrap(),
        AcceptOutcome::EndpointStopped | AcceptOutcome::Closed => panic!("server stopped"),
    }
}

#[tokio::test]
async fn failed_rebind_leaves_dialer_retryable_on_next_attempt() {
    let server = loopback_server().await;
    let dialer = Dialer::bind(loopback_spec(SecretKey::generate(), Vec::new())).await.unwrap();

    dialer.simulate_driver_stop().await;
    dialer.fail_next_bind.store(1, Ordering::SeqCst);
    let failed = dialer.dial(server.addr(), &[b"p"], DialOptions::default()).await;
    assert!(matches!(failed, Err(DialError::Bind(_))), "{:?}", failed.err());

    let (connected, accepted) = waiting::task::for_signal("recovery dial and accept", async {
        tokio::join!(dialer.dial(server.addr(), &[b"p"], DialOptions::default()), accept_one(&server))
    })
    .await;
    let outcome = connected.unwrap();
    assert!(outcome.rebound);
    assert_eq!(outcome.connection.remote_id(), server.id());
    assert_eq!(accepted.remote_id(), dialer.id());
    dialer.close().await;
    server.close().await;
}

#[tokio::test]
async fn dial_deadline_bounds_waiting_on_replace_lock_and_stays_recoverable() {
    let server = loopback_server().await;
    let dialer = Dialer::bind(loopback_spec(SecretKey::generate(), Vec::new())).await.unwrap();
    dialer.simulate_driver_stop().await;

    let held = dialer.replace_lock.lock().await;
    tokio::time::pause();
    let started = tokio::time::Instant::now();
    let bound = Duration::from_millis(60);
    let options = DialOptions { silent_within: None, within: Some(bound) };
    let timed_out = waiting::task::for_signal(
        "dial to time out waiting on replace_lock",
        dialer.dial(server.addr(), &[b"p"], options),
    )
    .await;
    assert!(matches!(timed_out, Err(DialError::TimedOut(_))), "{:?}", timed_out.err());
    let elapsed = started.elapsed();
    assert!(elapsed >= bound && elapsed <= bound + Duration::from_millis(2), "elapsed {elapsed:?}");
    tokio::time::resume();
    drop(held);

    let options = DialOptions { silent_within: None, within: Some(Duration::from_secs(3)) };
    let (connected, accepted) = waiting::task::for_signal("recovery dial and accept", async {
        tokio::join!(dialer.dial(server.addr(), &[b"p"], options), accept_one(&server))
    })
    .await;
    assert_eq!(connected.unwrap().connection.remote_id(), server.id());
    assert_eq!(accepted.remote_id(), dialer.id());

    dialer.close().await;
    server.close().await;
}

#[tokio::test]
async fn stale_snapshot_adopts_newer_generation_without_evicting_it() {
    let dialer = Dialer::bind(loopback_spec(SecretKey::generate(), Vec::new())).await.unwrap();
    let old = dialer.current_endpoint_for_test().unwrap();
    old.simulate_driver_stop().await;
    dialer.ensure_live().await.unwrap();
    let newer = dialer.current_endpoint_for_test().unwrap();
    assert!(!newer.same_instance(&old));

    drop(old);
    let (adopted, did_rebind) = dialer.replace().await.unwrap();
    assert!(!did_rebind);
    assert!(adopted.same_instance(&newer));
    assert!(dialer.current_endpoint_for_test().unwrap().same_instance(&newer));
    dialer.close().await;
}

#[tokio::test]
async fn cancelling_retire_still_closes_the_endpoint_in_the_background() {
    let endpoint = Endpoint::bind(build_spec(loopback_spec(SecretKey::generate(), Vec::new())).unwrap()).await.unwrap();
    let cancelled = tokio::select! {
        biased;
        () = endpoint.retire() => false,
        () = std::future::ready(()) => true,
    };
    assert!(cancelled, "retire completed synchronously before cancellation");

    waiting::task::wait("detached close to finish with zero waiters", || endpoint.is_closed()).await;

    waiting::task::for_signal("subsequent retire after background completion", endpoint.retire()).await;
    let target =
        EndpointAddr::new(SecretKey::generate().public()).with_ip_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, 9)));
    assert!(matches!(endpoint.connect(target, &[b"p"], DialOptions::default()).await, Err(DialError::Stopped(_))));
}

#[tokio::test]
async fn close_within_bounds_delayed_cleanup_and_starts_shutdown_with_zero_budget() {
    let dialer = Dialer::bind(loopback_spec(SecretKey::generate(), Vec::new())).await.unwrap();
    let (hold_tx, stalled_rx) = watch::channel(());
    dialer.current_endpoint_for_test().unwrap().shutdown.set(stalled_rx).unwrap();
    tokio::time::pause();
    let started = tokio::time::Instant::now();
    let bound = Duration::from_millis(40);
    waiting::task::for_signal("close_within to give up on stalled shutdown", dialer.close_within(bound)).await;
    let elapsed = started.elapsed();
    assert!(elapsed >= bound && elapsed <= bound + Duration::from_millis(2), "elapsed {elapsed:?}");
    tokio::time::resume();
    drop(hold_tx);

    let dialer = Dialer::bind(loopback_spec(SecretKey::generate(), Vec::new())).await.unwrap();
    let endpoint_closed = dialer.current_endpoint_for_test().unwrap().closed();
    dialer.close_within(Duration::ZERO).await;
    waiting::task::for_signal("zero-budget close_within to finish detached shutdown", endpoint_closed).await;
}

#[tokio::test]
async fn cancelled_retire_keeps_next_dialer_recovery_blocked_until_shutdown_completes() {
    let dialer = std::sync::Arc::new(Dialer::bind(loopback_spec(SecretKey::generate(), Vec::new())).await.unwrap());
    let old = dialer.current_endpoint_for_test().unwrap();
    let (hold_tx, stalled_rx) = watch::channel(());
    old.shutdown.set(stalled_rx).unwrap();
    old.mark_driver_stopped_for_test();

    // Poll first recovery into `old.retire()`, then cancel before shutdown finishes.
    let cancelled = tokio::select! {
        biased;
        _ = dialer.ensure_live() => false,
        () = std::future::ready(()) => true,
    };
    assert!(cancelled, "ensure_live completed while shutdown was still held");

    // Next recovery must still wait on `old`'s held shutdown rather than skipping ahead to bind.
    let second = std::pin::pin!(dialer.ensure_live());
    let mut second = second;
    let still_blocked = tokio::select! {
        biased;
        _ = &mut second => false,
        () = std::future::ready(()) => true,
    };
    assert!(still_blocked, "next recovery skipped unfinished retirement of old endpoint");

    // Release shutdown and verify the blocked recovery now finishes and installs a fresh endpoint.
    drop(hold_tx);
    waiting::task::for_signal("recovery to finish after shutdown", second).await.unwrap();
    let fresh = dialer.current_endpoint_for_test().unwrap();
    assert!(!fresh.same_instance(&old));
    assert!(fresh.is_usable());
    dialer.close().await;
}
