use std::time::Duration;

use print_shop::{CatalogClient, PrintShop, Rename, Storefront};
use rrpc::{Error, Profile, Side, Update, Wire};
use rrpc_iroh::Iroh;
use rrpc_runtime::{Compression, Connection, Duplex, Limits};
use rrpc_stdio::negotiate_profile;
use tokio::io::{duplex, split};
use tokio::time::timeout;

use super::shop::{Shop, title};
use super::{endpoint, peers};

const WITHIN: Duration = Duration::from_secs(5);

struct Other;

impl Profile for Other {
    const WIRE: Wire = Wire::new("other/1", 1024);
}

#[rrpc::protocol(profile = PrintShop, caller = Side::Initiator)]
trait Orders: print_shop::Labels {}

#[rrpc::protocol(profile = PrintShop, caller = Side::Responder)]
trait Callbacks: print_shop::Labels {}

async fn pipes<P: Profile>() -> (rrpc_stdio::Stdio, rrpc_stdio::Stdio) {
    let (a, b) = duplex(512);
    let ((ar, aw), (br, bw)) = (split(a), split(b));
    let limits = Limits::default();
    tokio::try_join!(
        negotiate_profile::<P>(ar, aw, Side::Initiator, vec![1], limits),
        negotiate_profile::<P>(br, bw, Side::Responder, vec![2], limits)
    )
    .unwrap()
}

async fn exchange(a: impl Duplex, b: impl Duplex) {
    let a = Connection::<PrintShop>::builder(a)
        .serve(Storefront::server(Shop::default()))
        .with_compression(Compression::Zstd)
        .start()
        .unwrap();
    let b = Connection::<PrintShop>::builder(b).serve(Storefront::server(Shop::default())).start().unwrap();
    let left = CatalogClient::new(a.client::<Storefront>().unwrap());
    let right = CatalogClient::new(b.client::<Storefront>().unwrap());
    let mut watch = left.titles().watch().await.unwrap();
    let mut reverse = right.titles().watch().await.unwrap();
    let long = "A".repeat(70_000);
    let (one, two) =
        tokio::try_join!(left.rename(title(&long)).into_future(), right.rename(title(&long)).into_future()).unwrap();
    assert_eq!(one, Rename::Accepted(title(&long)));
    assert_eq!(two, Rename::Accepted(title(&long)));
    assert!(matches!(watch.next().await,Ok(Update::Value(value)) if value==title(&long)));
    assert!(matches!(reverse.next().await,Ok(Update::Value(value)) if value==title(&long)));
    drop((watch, reverse));
    assert_eq!(left.current().await.unwrap(), title(&long));
    assert!(!a.is_stopped());
    a.close(Error::Unauthorized);
    assert!(a.is_stopped());
    a.close(Error::Disconnected);
    assert_eq!(a.closed().await, Error::Unauthorized);
    assert_eq!(b.closed().await, Error::Disconnected);
    assert!(b.is_stopped());
    assert_eq!(left.current().await, Err(Error::Unauthorized));
}

#[tokio::test]
async fn iroh_accepts_calls_in_both_directions_while_a_stream_has_only_a_partial_prefix() {
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let (a, b) = peers(&caller, &owner).await;
    let (mut send, _recv) = a.open_bi().await.unwrap();
    send.write_all(b"r").await.unwrap();
    timeout(WITHIN, exchange(Iroh::new(a), Iroh::new(b))).await.unwrap();
}

#[tokio::test]
async fn the_host_can_still_read_the_peers_close_code_after_the_accept_loop_ends() {
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let (a, b) = peers(&caller, &owner).await;
    let link = Connection::<PrintShop>::builder(Iroh::new(a.clone())).start().unwrap();
    b.close(42u32.into(), b"refused");
    assert_eq!(timeout(WITHIN, link.closed()).await.unwrap(), Error::Disconnected);
    drop(link);
    assert!(matches!(
        a.close_reason(),
        Some(iroh::endpoint::ConnectionError::ApplicationClosed(closed)) if closed.error_code == 42u32.into()
    ));
}

#[tokio::test]
async fn stdio_serves_the_same_profile_with_independent_send_policies() {
    let (a, b) = pipes::<PrintShop>().await;
    timeout(WITHIN, exchange(a, b)).await.unwrap();
}

#[tokio::test]
async fn the_initiator_and_responder_can_only_call_and_serve_their_own_directions() {
    let (a, b) = pipes::<PrintShop>().await;
    let a = Connection::<PrintShop>::builder(a).serve(Callbacks::server(Shop::default())).start().unwrap();
    let b = Connection::<PrintShop>::builder(b).serve(Orders::server(Shop::default())).start().unwrap();
    assert!(matches!(a.client::<Callbacks>(), Err(Error::Unauthorized)));
    assert!(matches!(b.client::<Orders>(), Err(Error::Unauthorized)));
    let orders = print_shop::LabelsClient::new(a.client::<Orders>().unwrap());
    let callbacks = print_shop::LabelsClient::new(b.client::<Callbacks>().unwrap());
    assert_eq!(orders.rename(title("A")).await.unwrap(), Rename::Accepted(title("A")));
    assert_eq!(callbacks.rename(title("B")).await.unwrap(), Rename::Accepted(title("B")));
    let (wrong, _peer) = pipes::<PrintShop>().await;
    let start = Connection::<PrintShop>::builder(wrong).serve(Orders::server(Shop::default())).start();
    assert!(matches!(start, Err(Error::Unauthorized)));
}

#[tokio::test]
async fn reject_a_different_profile_or_unavailable_encoding_before_dispatch() {
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let (a, _b) = peers(&caller, &owner).await;
    let start = Connection::<Other>::builder(Iroh::new(a)).start();
    assert!(matches!(start, Err(Error::Incompatible)));

    let (a, b) = pipes::<Other>().await;
    let start = Connection::<Other>::builder(a).serve(Storefront::server(Shop::default())).start();
    assert!(matches!(start, Err(Error::Incompatible)));
    let start = Connection::<Other>::builder(b).with_compression(Compression::Zstd).start();
    assert!(matches!(start, Err(Error::Incompatible)));
}

#[tokio::test]
async fn a_refused_replacement_leaves_the_existing_session_available() {
    let (a, b) = pipes::<PrintShop>().await;
    let mut link = Connection::<PrintShop>::builder(a).start().unwrap();
    let _serving = Connection::<PrintShop>::builder(b).serve(Storefront::server(Shop::default())).start().unwrap();
    let (other, _peer) = pipes::<Other>().await;
    assert_eq!(link.replace(Connection::builder(other)), Err(Error::Incompatible));
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let (other, _peer) = peers(&caller, &owner).await;
    assert_eq!(link.replace(Connection::builder(Iroh::new(other))), Err(Error::Unauthorized));
    assert_eq!(link.peer(), [1]);
    let client = CatalogClient::new(link.client::<Storefront>().unwrap());
    assert_eq!(client.rename(title("old")).await.unwrap(), Rename::Accepted(title("old")));
}

mod earlier {
    #[rrpc::protocol(profile = super::Other, subscription_open_timeout = super::WITHIN, subscription_read_timeout = super::WITHIN)]
    pub(super) trait Storefront: print_shop::Catalog {}
}

#[tokio::test]
async fn the_profile_limits_frames_and_scopes_prepared_calls_even_with_identical_method_names() {
    let (a, b) = pipes::<Other>().await;
    let _server = Connection::<Other>::builder(b).serve(earlier::Storefront::server(Shop::default())).start().unwrap();
    let link = Connection::<Other>::builder(a).start().unwrap();
    let small = CatalogClient::new(link.client::<earlier::Storefront>().unwrap());
    assert_eq!(small.rename(title(&"A".repeat(1025))).await, Err(Error::TooLarge));
    assert_eq!(small.current().await, Err(Error::Unavailable));

    let (c, d) = pipes::<PrintShop>().await;
    let _server = Connection::<PrintShop>::builder(d).serve(Storefront::server(Shop::default())).start().unwrap();
    let link = Connection::<PrintShop>::builder(c).start().unwrap();
    let catalog = CatalogClient::new(link.client::<Storefront>().unwrap());
    let rename = catalog.prepare_rename(title("new")).unwrap();
    assert_eq!(rename.send_on(&small).await, Err(Error::Incompatible));
    assert_eq!(small.current().await, Err(Error::Unavailable));
    assert_eq!(rename.send_on(&catalog).await.unwrap(), Rename::Accepted(title("new")));
}

#[tokio::test]
async fn the_profile_leaves_room_for_the_page_envelope_on_small_frames() {
    let shop = Shop::default();
    let (a, b) = pipes::<PrintShop>().await;
    let _writer = Connection::<PrintShop>::builder(b).serve(Storefront::server(shop.clone())).start().unwrap();
    let writer = Connection::<PrintShop>::builder(a).start().unwrap();
    let catalog = CatalogClient::new(writer.client::<Storefront>().unwrap());
    let large = title(&"A".repeat(4096));
    catalog.rename(large.clone()).await.unwrap();

    let (c, d) = pipes::<Other>().await;
    let _reader = Connection::<Other>::builder(d).serve(earlier::Storefront::server(shop)).start().unwrap();
    let reader = Connection::<Other>::builder(c).start().unwrap();
    let client = CatalogClient::new(reader.client::<earlier::Storefront>().unwrap());

    assert_eq!(client.titles().snapshot().await.unwrap(), [large]);
}

#[tokio::test]
async fn clients_share_admission_and_explicit_close_ends_recovery() {
    let (a, b) = pipes::<PrintShop>().await;
    let server = Connection::<PrintShop>::builder(b).serve(Storefront::server(Shop::default())).start().unwrap();
    let limits = Limits { watches: 1, ..Limits::default() };
    let link = Connection::<PrintShop>::builder(a).with_limits(limits).start().unwrap();
    let one = CatalogClient::new(link.client::<Storefront>().unwrap());
    let two = CatalogClient::new(link.client::<Storefront>().unwrap());
    let mut watch = one.titles().watch().await.unwrap();
    assert!(matches!(two.titles().watch().await, Err(Error::Overloaded)));

    drop(server);
    assert_eq!(timeout(WITHIN, link.closed()).await.unwrap(), Error::Disconnected);
    link.close(Error::Unauthorized);
    assert!(matches!(timeout(WITHIN, watch.next()).await, Ok(Err(Error::Unauthorized))));
    assert_eq!(two.current().await, Err(Error::Unauthorized));
}

#[tokio::test]
async fn clients_do_not_keep_the_transport_open_after_the_owner_leaves() {
    let (a, b) = pipes::<PrintShop>().await;
    let server = Connection::<PrintShop>::builder(b).serve(Storefront::server(Shop::default())).start().unwrap();
    let client = Connection::<PrintShop>::builder(a).start().unwrap();
    let catalog = CatalogClient::new(client.client::<Storefront>().unwrap());
    let mut watch = catalog.titles().watch().await.unwrap();
    drop(client);
    assert_eq!(timeout(WITHIN, server.closed()).await.unwrap(), Error::Disconnected);
    assert!(matches!(timeout(WITHIN, watch.next()).await, Ok(Err(Error::Disconnected))));
    assert_eq!(catalog.current().await, Err(Error::Disconnected));
}

async fn frame_header(catalog: &CatalogClient, peer: &iroh::endpoint::Connection) -> u32 {
    let pending = catalog.rename(title(&"A".repeat(8192))).enqueue().unwrap();
    let (_send, mut recv) = timeout(WITHIN, peer.accept_bi()).await.unwrap().unwrap();
    let mut header = [0_u8; 8];
    recv.read_exact(&mut header).await.unwrap();
    assert_eq!(header[..4], rrpc_iroh::PREFIX);
    drop(pending);
    u32::from_be_bytes(header[4..].try_into().unwrap())
}

#[tokio::test]
async fn an_existing_client_uses_the_replacement_links_own_send_policy() {
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let (a, b) = peers(&caller, &owner).await;
    let mut link = Connection::<PrintShop>::builder(Iroh::new(a)).with_compression(Compression::Zstd).start().unwrap();
    let client = CatalogClient::new(link.client::<Storefront>().unwrap());
    assert_eq!(frame_header(&client, &b).await >> 28, 8);

    let (c, d) = peers(&caller, &owner).await;
    link.replace(Connection::builder(Iroh::new(c))).unwrap();

    let plain = frame_header(&client, &d).await;
    assert_eq!(plain >> 28, 0);
    assert!(plain > 8192);
}

#[tokio::test]
async fn a_raw_session_also_checks_the_protocol_before_replacement() {
    let (a, _peer) = pipes::<PrintShop>().await;
    let (b, _other) = pipes::<Other>().await;
    let session = rrpc_runtime::Session::new(a, Limits::default());
    assert_eq!(session.replace(b), Err(Error::Incompatible));
}

#[tokio::test]
async fn two_clients_share_the_call_budget_even_when_enqueued_off_the_runtime() {
    let (a, b) = pipes::<PrintShop>().await;
    let limits = Limits { calls: 1, ..Limits::default() };
    let shop = Shop::default();
    let committed = shop.interrupt_after_commit().await;
    let _serving = Connection::<PrintShop>::builder(b).serve(Storefront::server(shop)).start().unwrap();
    let handle = tokio::runtime::Handle::current();
    let (link, pending) = std::thread::spawn(move || {
        let link = Connection::<PrintShop>::builder(a).with_limits(limits).start_on(handle).unwrap();
        let catalog = CatalogClient::new(link.client::<Storefront>().unwrap());
        let pending = catalog.rename(title("held")).enqueue().unwrap();
        (link, pending)
    })
    .join()
    .unwrap();
    timeout(WITHIN, committed).await.unwrap().unwrap();

    let second = CatalogClient::new(link.client::<Storefront>().unwrap());
    assert!(matches!(second.current().enqueue(), Err(Error::Overloaded)));
    link.close(Error::Disconnected);
    assert_eq!(timeout(WITHIN, pending).await.unwrap(), Err(Error::Disconnected));
}
