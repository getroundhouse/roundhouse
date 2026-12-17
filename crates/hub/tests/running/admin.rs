use client_endpoint::{Offer, Selected};
use protocol::client::admin_v1::{AdminClient, AdminV1};
use protocol::client::projects::{ProjectsClient, Rename};
use protocol::client_to_hub::ClientToHub;
use protocol::dialing::ClientProtocol;
use rrpc_runtime::{Limits, Session};

use super::{Running, WITHIN};
use crate::Device;

#[tokio::test(flavor = "multi_thread")]
async fn admin_streams_are_independent_limited_to_recovery_and_revoked_together() {
    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    let id = device.pair(pairing.link.code.as_str(), "phone").await.unwrap();
    let (Selected::Admin(connection), _) =
        device.endpoint.negotiate(&device.hub, Offer::Admin).await.unwrap().into_parts()
    else {
        panic!("the hub selected the application protocol for recovery");
    };
    assert_eq!(connection.alpn(), ClientProtocol::Admin1.alpn());
    // Leave the first stream unfinished. Its reader must not hold up another stream or own the connection.
    let (mut send, recv) = connection.open_bi().await.unwrap();
    send.write_all(b"r").await.unwrap();
    let session = Session::new(rrpc_iroh::Iroh::new(connection.clone()), Limits::default());
    let admin = AdminClient::new(AdminV1::client(session.clone()));
    let status = admin.inspect().await.unwrap();
    assert_eq!(status.pid, running.local.hub_status().unwrap().pid);
    assert_eq!(status.clients, 2);
    assert_eq!(status.requests, 1);
    drop((send, recv));

    let projects = ProjectsClient::new(ClientToHub::client(session));
    let request = Rename { project: "test".into(), name: "test".into() };
    assert_eq!(projects.rename(request).await.unwrap_err(), rrpc::Error::Incompatible);
    assert_eq!(admin.inspect().await.unwrap().pid, status.pid);

    running.local.device_revoke(&id).unwrap();
    let reason = tokio::time::timeout(WITHIN, connection.closed()).await.expect("admin connection stayed open");
    assert!(client_endpoint::not_listed(&reason), "{reason}");
    let refused = device.endpoint.negotiate(&device.hub, Offer::Admin).await;
    match refused {
        Ok(peer) => assert!(client_endpoint::not_listed(
            &tokio::time::timeout(WITHIN, peer.connection().closed()).await.unwrap()
        )),
        Err(error) => assert!(matches!(error, client_endpoint::DialError::NotListed)),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_versioned_client_cannot_select_another_version_in_hello() {
    use protocol::client::{ClientRequest, ErrorCode, Hello, ReplyOutcome};

    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    device.pair(pairing.link.code.as_str(), "phone").await.unwrap();
    let (Selected::Client(dialed), _) =
        device.endpoint.negotiate(&device.hub, Offer::Control).await.unwrap().into_parts()
    else {
        panic!("the hub selected recovery despite a shared application protocol");
    };
    assert_eq!(dialed.connection.alpn(), ClientProtocol::V6.alpn());
    let mut peer = crate::Asking { dialed, next: 1 };
    let hello = Hello {
        protocol_version: 5,
        oldest_protocol_version: None,
        client: "phone".into(),
        device: None,
        streams: false,
        durable_retries_v1: false,
        rrpc: protocol::client::Rrpc::default(),
    };
    let reply = peer.ask(ClientRequest::Hello(hello)).await;
    assert!(matches!(reply, ReplyOutcome::Error(error) if error.code == ErrorCode::VersionMismatch));
}

/// Pin the original framing and refusal independently of the generated client. A request to stop
/// only if idle must never become unconditional shutdown, including across a protocol break.
#[tokio::test(flavor = "multi_thread")]
async fn admin_one_refuses_conditional_shutdown_and_out_of_profile_frames_on_the_original_wire() {
    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    device.pair(pairing.link.code.as_str(), "phone").await.unwrap();
    let (Selected::Admin(connection), _) =
        device.endpoint.negotiate(&device.hub, Offer::Admin).await.unwrap().into_parts()
    else {
        panic!("expected admin v1");
    };
    // A Start with a unit argument, no watch and five seconds remaining.
    let request = b"\xa5\x01\x67AdminV1\x02\x76Admin.shutdown_if_idle\x03\x41\x80\x06\xf4\x07\x82\x05\x00";
    let length = u32::try_from(request.len()).unwrap();
    // Admin 1 treats all 32 bits as a plain length. Both an oversized frame and the Zstd tag
    // must be refused from the header alone, even if the peer never sends the promised body.
    for (header, body, error) in [
        (length, request.as_slice(), 3), // Unsupported
        (16 * 1024 + 1, &[][..], 9),     // TooLarge
        (0x8000_0000 | length, &[][..], 9),
    ] {
        let (mut send, mut recv) = connection.open_bi().await.unwrap();
        send.write_all(b"rrp\x01").await.unwrap();
        send.write_all(&header.to_be_bytes()).await.unwrap();
        send.write_all(body).await.unwrap();
        send.finish().unwrap();
        let reply = tokio::time::timeout(WITHIN, recv.read_to_end(100)).await.unwrap().unwrap();
        assert_eq!(reply, [0, 0, 0, 5, 0x82, 1, 0xa1, 1, error], "header {header:#x}");
    }
    assert!(running.local.hub_status().is_ok());
}

/// No stream is visible to the hub until the first byte. A completed handshake alone cannot preserve access.
#[tokio::test(flavor = "multi_thread")]
async fn revocation_between_handshake_and_first_request_blocks_every_listed_protocol() {
    let running = Running::start().await;
    let pairing = running.local.pairing_start().unwrap();
    let device = Device::of(&pairing.link).await;
    let id = device.pair(pairing.link.code.as_str(), "phone").await.unwrap();
    let (Selected::Admin(admin), _) = device.endpoint.negotiate(&device.hub, Offer::Admin).await.unwrap().into_parts()
    else {
        panic!("expected admin v1");
    };
    let (Selected::Client(mut app), _) =
        device.endpoint.negotiate(&device.hub, Offer::Control).await.unwrap().into_parts()
    else {
        panic!("expected the application");
    };
    let primary = device.endpoint.negotiate(&device.hub, Offer::Application).await.unwrap();
    assert_eq!(primary.connection().alpn(), ClientProtocol::V7.alpn());
    let (mut first, _read) = primary.connection().open_bi().await.unwrap();
    let mut legacy = device.dial().await.unwrap();
    let (mut send, _recv) = admin.open_bi().await.unwrap();
    assert_eq!(app.connection.alpn(), ClientProtocol::V6.alpn());
    assert_eq!(legacy.connection.alpn(), ClientProtocol::Legacy.alpn());

    running.local.device_revoke(&id).unwrap();
    send.write_all(b"r").await.unwrap();
    first.write_all(b"r").await.unwrap();
    app.send.write_all(b"{").await.unwrap();
    legacy.send.write_all(b"{").await.unwrap();
    for connection in [admin, primary.connection().clone(), app.connection, legacy.connection] {
        let reason = tokio::time::timeout(WITHIN, connection.closed()).await.expect("key was not checked again");
        assert!(client_endpoint::not_listed(&reason), "{reason}");
    }
}
