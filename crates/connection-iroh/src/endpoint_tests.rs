use std::net::{Ipv4Addr, SocketAddr};

use iroh::endpoint::{ConnectWithOptsError, QuicConnectError};
use iroh::{EndpointAddr, RelayMode, SecretKey};

use crate::endpoint::{AcceptOutcome, build_spec, connect_opts_stopped};
use crate::{BindSockets, DialError, DialOptions, Endpoint, EndpointSpec};

async fn bind_loopback() -> Endpoint {
    let spec = EndpointSpec {
        key: SecretKey::generate(),
        sockets: BindSockets::Loopback(0),
        relay: RelayMode::Disabled,
        alpns: Vec::new(),
        silent_within: None,
        portmapper: false,
    };
    Endpoint::bind(build_spec(spec).unwrap()).await.unwrap()
}

#[test]
fn connect_opts_stopped_distinguishes_stopped_endpoint_from_other_errors() {
    let stopping = ConnectWithOptsError::from(QuicConnectError::EndpointStopping);
    let invalid = ConnectWithOptsError::from(QuicConnectError::InvalidServerName("hub".into()));

    assert!(connect_opts_stopped(&stopping));
    assert!(!connect_opts_stopped(&invalid));
}

#[tokio::test]
async fn accept_distinguishes_driver_stop_from_intentional_close() {
    let crashed = bind_loopback().await;
    crashed.simulate_driver_stop().await;
    assert!(matches!(crashed.accept().await, AcceptOutcome::EndpointStopped));
    assert!(!crashed.is_usable());

    let closed = bind_loopback().await;
    closed.close().await;
    assert!(matches!(closed.accept().await, AcceptOutcome::Closed));
    assert!(!closed.is_usable());
}

#[tokio::test]
async fn connect_distinguishes_driver_stop_from_intentional_close() {
    let target =
        EndpointAddr::new(SecretKey::generate().public()).with_ip_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, 9)));

    let crashed = bind_loopback().await;
    crashed.simulate_driver_stop().await;
    assert!(matches!(
        crashed.connect(target.clone(), &[b"test"], DialOptions::default()).await,
        Err(DialError::Stopped(_))
    ));
    assert!(!crashed.is_usable());

    let retired = bind_loopback().await;
    retired.retire().await;
    assert!(matches!(
        retired.connect(target.clone(), &[b"test"], DialOptions::default()).await,
        Err(DialError::Stopped(_))
    ));
    assert!(!retired.is_usable());

    let closed = bind_loopback().await;
    closed.close().await;
    assert!(matches!(closed.connect(target, &[b"test"], DialOptions::default()).await, Err(DialError::Closed)));
    assert!(!closed.is_usable());
}
