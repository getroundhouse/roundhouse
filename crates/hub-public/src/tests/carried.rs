use std::net::SocketAddr;
use std::time::Duration;

use connection_iroh::{EndpointId, SecretKey};
use public_address::HubName;
use rcgen::{CertificateParams, KeyPair};
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::sign::CertifiedKey;
use rustls::version::{TLS12, TLS13};

use super::gateway::{Gateway, get};
use crate::Issuer;
use crate::entrance::{Entrance, Limits};
use crate::oidc::Files;
use crate::own_names::OwnNames;

const HUB: &str = "hqaceowa9oqbjgz56urj1573rou4hoxrc1p3gufr1scts6n1zbko";
const ANOTHER: &str = "yyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyy";

/// One that's good for both hubs' names, so only the hub's own check tells them apart.
fn certificate() -> (CertifiedKey, CertificateDer<'static>) {
    certificate_for(&[HUB, ANOTHER].map(|hub| hub.parse().unwrap()))
}

pub(super) fn certificate_for(hubs: &[HubName]) -> (CertifiedKey, CertificateDer<'static>) {
    let key = KeyPair::generate().unwrap();
    let names: Vec<_> = hubs.iter().map(|hub| hub.hostnames("hubs.example")).collect();
    let certificate = CertificateParams::new(names.concat()).unwrap().self_signed(&key).unwrap().der().clone();
    let key = PrivatePkcs8KeyDer::from(key.serialize_der());
    let certified = CertifiedKey::from_der(vec![certificate.clone()], key.into(), &aws_lc_rs::default_provider());
    (certified.unwrap(), certificate)
}

async fn open(gateway: &Gateway, certificate: CertifiedKey, limits: Limits) -> (Entrance, EndpointId) {
    let hub = HUB.parse().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let files = Issuer::on_domain(dir.path(), "hubs.example".to_owned()).files(hub).unwrap();
    open_showing(gateway, hub, certificate, files, limits).await
}

pub(super) async fn open_showing(
    gateway: &Gateway,
    hub: HubName,
    certificate: CertifiedKey,
    files: Files,
    limits: Limits,
) -> (Entrance, EndpointId) {
    let key = SecretKey::generate();
    let id = key.public();
    let names = OwnNames::new(hub, "hubs.example".to_owned(), certificate);
    (Entrance::open(key, gateway.relay.mode(), names, files, limits).await.unwrap(), id)
}

#[tokio::test]
async fn a_hub_answers_over_either_tls_and_only_for_its_own_names() {
    let gateway = Gateway::start().await;
    let (certified, certificate) = certificate();
    let (entrance, hub) = open(&gateway, certified, Limits::DEFAULT).await;

    for version in [&TLS12, &TLS13] {
        let connection = gateway.reach(hub).await;
        let hostname = format!("oidc.{HUB}.hubs.example");
        let asked = get(&connection, &hostname, &certificate, version);
        let (_, answer) = waiting::task::for_signal("the hub's answer", asked).await.unwrap();

        assert!(answer.starts_with("HTTP/1.1 404 "), "{answer}");
        assert!(connection.close_reason().is_none(), "the hub left the connection for the gateway to close");
    }
    for another in
        [format!("oidc.{ANOTHER}.hubs.example"), format!("{ANOTHER}.hubs.example"), "hubs.example".to_owned()]
    {
        let connection = gateway.reach(hub).await;
        let asked = get(&connection, &another, &certificate, &TLS13);
        assert!(waiting::task::for_signal("the refusal", asked).await.is_err(), "{another}");
    }
    entrance.close().await;
}

#[tokio::test]
async fn the_hubs_address_shows_a_page_that_says_which_hub_it_is() {
    let gateway = Gateway::start().await;
    let (certified, certificate) = certificate();
    let (entrance, hub) = open(&gateway, certified, Limits::DEFAULT).await;
    let connection = gateway.reach(hub).await;

    let address = format!("{HUB}.hubs.example");
    let asked = get(&connection, &address, &certificate, &TLS13);
    let (_, answer) = waiting::task::for_signal("the hub's page", asked).await.unwrap();

    assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
    assert!(answer.contains("content-security-policy: default-src 'none'"), "{answer}");
    assert!(answer.contains("Hello from your hub"), "{answer}");
    assert!(answer.replace("<wbr />", "").contains(&format!("<code>{HUB}</code>")), "{answer}");
    entrance.close().await;
}

#[tokio::test]
async fn a_hub_takes_only_so_many_connections_with_one_stream_each_and_ends_each_after_a_while() {
    let gateway = Gateway::start().await;
    let limits = Limits { within: Duration::from_secs(3), at_once: 2 };
    let (entrance, hub) = open(&gateway, certificate().0, limits).await;

    let idle = [gateway.reach(hub).await, gateway.reach(hub).await];
    assert!(gateway.dial(hub).await.is_err(), "a third connection was let in");
    let _stream = idle[0].open_bi().await.unwrap();
    tokio::select! {
        biased;
        _ = idle[0].open_bi() => panic!("a second stream was let in"),
        _ = idle[0].open_uni() => panic!("a stream of another kind was let in"),
        () = std::future::ready(()) => {}
    }

    for connection in idle {
        waiting::task::for_signal("the hub to end an idle connection", connection.closed()).await;
    }
    gateway.reach(hub).await;
    entrance.close().await;
}

#[tokio::test]
async fn a_stranger_who_dials_a_hub_is_told_no_address_of_its_machine() {
    let gateway = Gateway::start().await;
    let (entrance, hub) = open(&gateway, certificate().0, Limits::DEFAULT).await;
    gateway.reach(hub).await;

    // What iroh tells whoever dials it.
    let told = entrance.listener.current_endpoint().unwrap().addr();

    assert_eq!(told.relay_urls().count(), 1);
    assert_eq!(told.ip_addrs().collect::<Vec<_>>(), Vec::<&SocketAddr>::new());
    entrance.close().await;
}
