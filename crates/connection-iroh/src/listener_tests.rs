use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use iroh::{RelayMode, SecretKey};

use crate::{
    BindEndpoint, BindSockets, DialOptions, Dialer, Endpoint, EndpointBinder, EndpointSpec, LiveEndpoint,
    OnListenerRebound, RecoveringListener, TransportError,
};

struct TestBinder {
    key: SecretKey,
    fail_next: AtomicUsize,
}

impl BindEndpoint for TestBinder {
    type Error = TransportError;

    async fn bind(&self, binder: &EndpointBinder) -> Result<Endpoint, Self::Error> {
        if self.fail_next.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok() {
            return Err(TransportError::Bind("transient".into()));
        }
        binder
            .bind(EndpointSpec {
                key: self.key.clone(),
                sockets: BindSockets::Loopback(0),
                relay: RelayMode::Disabled,
                alpns: vec![b"test".to_vec()],
                silent_within: None,
                portmapper: false,
            })
            .await
    }
}

struct CountRebounds(AtomicUsize);

impl OnListenerRebound for CountRebounds {
    async fn on_rebound(&self, _endpoint: &Endpoint) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn cancelled_accept_during_rebind_leaves_listener_recoverable() {
    let listener = Arc::new(
        RecoveringListener::bind(
            TestBinder { key: SecretKey::generate(), fail_next: AtomicUsize::new(0) },
            CountRebounds(AtomicUsize::new(0)),
        )
        .await
        .unwrap(),
    );
    listener.binder().fail_next.store(100, Ordering::SeqCst);
    listener.simulate_driver_stop().await;

    // Cancel the first accept once a failed rebind attempt puts it into backoff inside recover().
    tokio::select! {
        biased;
        incoming = listener.accept() => panic!("accept returned while rebind was failing: {incoming:?}"),
        () = waiting::task::wait("rebind attempt to fail and enter backoff", || {
            listener.current_endpoint().is_none() && listener.binder().fail_next.load(Ordering::SeqCst) < 100
        }) => {}
    }

    // A bounded live lookup must fail fast as Unavailable rather than hanging.
    assert!(matches!(listener.live_endpoint_within(Duration::from_millis(50)).await, LiveEndpoint::Unavailable));

    // Allow rebinding to succeed and confirm the next accept resumes from NeedsRebind and accepts a peer.
    listener.binder().fail_next.store(0, Ordering::SeqCst);
    let accepting = {
        let listener = listener.clone();
        tokio::spawn(async move {
            let incoming = listener.accept().await?;
            incoming.await.ok()
        })
    };
    let rebound = match listener.live_endpoint_within(Duration::from_secs(3)).await {
        LiveEndpoint::Ready(view) => view,
        LiveEndpoint::Unavailable | LiveEndpoint::Closed => panic!("listener did not recover"),
    };

    let client = Dialer::bind(EndpointSpec {
        key: SecretKey::generate(),
        sockets: BindSockets::Loopback(0),
        relay: RelayMode::Disabled,
        alpns: Vec::new(),
        silent_within: None,
        portmapper: false,
    })
    .await
    .unwrap();
    let dial = client
        .dial(rebound.addr(), &[b"test"], DialOptions { within: Some(Duration::from_secs(2)), ..Default::default() })
        .await;
    assert!(dial.is_ok());
    assert!(accepting.await.unwrap().is_some());

    listener.close().await;
    assert!(matches!(listener.live_endpoint_within(Duration::from_millis(50)).await, LiveEndpoint::Closed));
    assert!(listener.accept().await.is_none());
    client.close().await;
}

#[tokio::test]
async fn close_is_absorbing_and_cancels_in_flight_rebind_backoff() {
    let listener = Arc::new(
        RecoveringListener::bind(
            TestBinder { key: SecretKey::generate(), fail_next: AtomicUsize::new(0) },
            CountRebounds(AtomicUsize::new(0)),
        )
        .await
        .unwrap(),
    );
    listener.binder().fail_next.store(100, Ordering::SeqCst);
    let accepting = {
        let listener = listener.clone();
        tokio::spawn(async move { listener.accept().await })
    };

    listener.simulate_driver_stop().await;
    waiting::task::wait("listener to enter rebinding", || listener.current_endpoint().is_none()).await;

    waiting::task::for_signal("close to cancel in-flight rebind backoff", listener.close()).await;
    assert!(waiting::task::for_signal("accepting task to stop", accepting).await.unwrap().is_none());
    assert!(listener.is_closed());
    assert!(matches!(listener.live_endpoint_within(Duration::from_millis(50)).await, LiveEndpoint::Closed));
    assert!(listener.accept().await.is_none());
}

#[tokio::test]
async fn cancelled_retire_keeps_next_listener_accept_blocked_until_shutdown_completes() {
    let listener = Arc::new(
        RecoveringListener::bind(
            TestBinder { key: SecretKey::generate(), fail_next: AtomicUsize::new(0) },
            CountRebounds(AtomicUsize::new(0)),
        )
        .await
        .unwrap(),
    );
    let old = listener.current_endpoint().unwrap();
    let (hold_tx, stalled_rx) = tokio::sync::watch::channel(());
    old.shutdown.set(stalled_rx).unwrap();
    old.mark_driver_stopped_for_test();

    // Poll first accept into `old.retire()`, then cancel before shutdown finishes.
    let cancelled = tokio::select! {
        biased;
        _ = listener.accept() => false,
        () = std::future::ready(()) => true,
    };
    assert!(cancelled, "accept completed while shutdown was still held");

    // Next accept must remain blocked on `old`'s shutdown and NOT bind a replacement yet.
    let acceptor = {
        let listener = listener.clone();
        tokio::spawn(async move { listener.accept().await })
    };
    tokio::task::yield_now().await;
    assert_eq!(
        listener.hooks().0.load(Ordering::SeqCst),
        0,
        "next accept skipped unfinished retirement and bound a replacement"
    );
    assert!(listener.current_endpoint().is_some_and(|ep| ep.same_instance(&old)));

    // Release shutdown and verify accept proceeds to rebind once.
    drop(hold_tx);
    let fresh = match listener.live_endpoint_within(Duration::from_secs(2)).await {
        LiveEndpoint::Ready(endpoint) => endpoint,
        LiveEndpoint::Unavailable | LiveEndpoint::Closed => panic!("listener did not rebind after shutdown released"),
    };
    assert!(!fresh.same_instance(&old));
    assert_eq!(listener.hooks().0.load(Ordering::SeqCst), 1);

    listener.close().await;
    assert!(waiting::task::for_signal("acceptor to stop after close", acceptor).await.unwrap().is_none());
}
