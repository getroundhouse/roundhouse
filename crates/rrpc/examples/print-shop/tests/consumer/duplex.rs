use std::time::Duration;

use print_shop::{CatalogClient, PrintShop, Rename, Storefront};
use rrpc::{AtRevision, Error, Profile, Side, Update, Wire};
use rrpc_iroh::Iroh;
use rrpc_runtime::{Channel, Compression, Connection, Duplex, Limits, Session};
use rrpc_stdio::negotiate_profile;
use tokio::io::{duplex, split};
use waiting::task::for_signal;

use super::shop::{Shop, title};
use super::transport::connected;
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

pub(super) async fn pipes<P: Profile>() -> (rrpc_stdio::Stdio, rrpc_stdio::Stdio) {
    pipes_with_initiator::<P>(vec![2]).await
}

async fn pipes_with_initiator<P: Profile>(initiator: Vec<u8>) -> (rrpc_stdio::Stdio, rrpc_stdio::Stdio) {
    let (a, b) = duplex(512);
    let ((ar, aw), (br, bw)) = (split(a), split(b));
    let limits = Limits::default();
    tokio::try_join!(
        negotiate_profile::<P>(ar, aw, Side::Initiator, vec![1], limits),
        negotiate_profile::<P>(br, bw, Side::Responder, initiator, limits)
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
    let left_session = connected(Storefront::spec(), a.channel()).unwrap();
    let right_session = connected(Storefront::spec(), b.channel()).unwrap();
    let left = CatalogClient::new(left_session.client());
    let right = CatalogClient::new(right_session.client());
    let mut watch = left.title().watch().await.unwrap();
    let mut reverse = right.title().watch().await.unwrap();
    let long = "A".repeat(70_000);
    let (one, two) =
        tokio::try_join!(left.rename(title(&long)).into_future(), right.rename(title(&long)).into_future()).unwrap();
    assert_eq!(one, Rename::Accepted(AtRevision { value: title(&long), revision: 1 }));
    assert_eq!(two, Rename::Accepted(AtRevision { value: title(&long), revision: 1 }));
    assert!(matches!(watch.next().await,Ok(Update::Value(value)) if value==title(&long)));
    assert!(matches!(reverse.next().await,Ok(Update::Value(value)) if value==title(&long)));
    drop((watch, reverse));
    assert_eq!(left.current().await.unwrap(), Some(title(&long)));
    assert!(!a.is_stopped());
    left_session.end(Error::Unauthorized);
    a.close(Error::Unauthorized);
    assert!(a.is_stopped());
    a.close(Error::Disconnected);
    assert_eq!(a.closed().await, Error::Unauthorized);
    assert_eq!(b.closed().await, Error::Disconnected);
    assert!(b.is_stopped());
    assert_eq!(left.current().await, Err(Error::Unauthorized));
}

#[tokio::test]
async fn iroh_accepts_calls_in_both_directions_while_a_stream_has_only_a_partial_frame_length() {
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let (a, b) = peers(&caller, &owner).await;
    let (mut send, _recv) = a.open_bi().await.unwrap();
    send.write_all(&[0]).await.unwrap();
    for_signal("iroh bidirectional exchange", exchange(Iroh::new(a), Iroh::new(b))).await;
}

#[tokio::test]
async fn the_host_can_still_read_the_peers_close_code_after_the_accept_loop_ends() {
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let (a, b) = peers(&caller, &owner).await;
    let link = Connection::<PrintShop>::builder(Iroh::new(a.clone())).start().unwrap();
    b.close(42u32.into(), b"refused");
    assert_eq!(for_signal("link closed", link.closed()).await, Error::Disconnected);
    drop(link);
    assert!(matches!(
        a.close_reason(),
        Some(iroh::endpoint::ConnectionError::ApplicationClosed(closed)) if closed.error_code == 42u32.into()
    ));
}

#[tokio::test]
async fn stdio_serves_the_same_profile_with_independent_send_policies() {
    let (a, b) = pipes::<PrintShop>().await;
    for_signal("stdio bidirectional exchange", exchange(a, b)).await;
}

#[tokio::test]
async fn the_initiator_and_responder_can_only_call_and_serve_their_own_directions() {
    let (a, b) = pipes::<PrintShop>().await;
    let a = Connection::<PrintShop>::builder(a).serve(Callbacks::server(Shop::default())).start().unwrap();
    let b = Connection::<PrintShop>::builder(b).serve(Orders::server(Shop::default())).start().unwrap();
    assert!(matches!(connected(Callbacks::spec(), a.channel()), Err(Error::Unauthorized)));
    assert!(matches!(connected(Orders::spec(), b.channel()), Err(Error::Unauthorized)));
    let initiator = connected(Orders::spec(), a.channel()).unwrap();
    let responder = connected(Callbacks::spec(), b.channel()).unwrap();
    let orders = print_shop::LabelsClient::new(initiator.client());
    let callbacks = print_shop::LabelsClient::new(responder.client());
    orders.rename(title("A")).await.unwrap();
    assert_eq!(orders.current().await.unwrap(), Some(title("A")));
    callbacks.rename(title("B")).await.unwrap();
    assert_eq!(callbacks.current().await.unwrap(), Some(title("B")));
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
    let link = Connection::<PrintShop>::builder(a).start().unwrap();
    let _serving = Connection::<PrintShop>::builder(b).serve(Storefront::server(Shop::default())).start().unwrap();
    let mut session = Session::new(Storefront::spec());
    let client = CatalogClient::new(session.client());
    session.authenticated(link.channel()).unwrap();

    let (other, _peer) = pipes::<Other>().await;
    let other = Connection::<Other>::builder(other).start().unwrap();
    assert_eq!(session.authenticated(other.channel()), Err(Error::Incompatible));

    let (limited, _peer) = pipes::<PrintShop>().await;
    let limits = Limits { calls: 1, ..Limits::default() };
    let limited = Connection::<PrintShop>::builder(limited).with_limits(limits).start().unwrap();
    assert_eq!(session.authenticated(limited.channel()), Err(Error::Incompatible));

    let (_peer, reversed) = pipes_with_initiator::<PrintShop>(link.peer()).await;
    let reversed = Connection::<PrintShop>::builder(reversed).start().unwrap();
    assert_eq!(session.authenticated(reversed.channel()), Err(Error::Incompatible));

    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let (other, _peer) = peers(&caller, &owner).await;
    let other = Connection::<PrintShop>::builder(Iroh::new(other)).start().unwrap();
    assert_eq!(session.authenticated(other.channel()), Err(Error::Unauthorized));
    assert_eq!(link.peer(), [1]);
    assert_eq!(
        client.rename(title("old")).await.unwrap(),
        Rename::Accepted(AtRevision { value: title("old"), revision: 1 })
    );
}

mod earlier {
    #[rrpc::protocol(profile = super::Other, subscription_open_timeout = super::WITHIN, subscription_read_timeout = super::WITHIN)]
    pub(super) trait Storefront: print_shop::Catalog {}
}

#[tokio::test]
async fn the_profile_limits_frames_even_with_identical_method_names() {
    let (a, b) = pipes::<Other>().await;
    let _server = Connection::<Other>::builder(b).serve(earlier::Storefront::server(Shop::default())).start().unwrap();
    let link = Connection::<Other>::builder(a).start().unwrap();
    let earlier = connected(earlier::Storefront::spec(), link.channel()).unwrap();
    let small = CatalogClient::new(earlier.client());
    assert_eq!(small.rename(title(&"A".repeat(1025))).await, Err(Error::TooLarge));
    assert_eq!(small.current().await, Ok(None));

    let (c, d) = pipes::<PrintShop>().await;
    let _server = Connection::<PrintShop>::builder(d).serve(Storefront::server(Shop::default())).start().unwrap();
    let link = Connection::<PrintShop>::builder(c).start().unwrap();
    let session = connected(Storefront::spec(), link.channel()).unwrap();
    let catalog = CatalogClient::new(session.client());

    assert_eq!(small.current().await, Ok(None));
    assert_eq!(
        catalog.rename(title("new")).await.unwrap(),
        Rename::Accepted(AtRevision { value: title("new"), revision: 1 })
    );
}

#[tokio::test]
async fn the_profile_leaves_room_for_the_page_envelope_on_small_frames() {
    let shop = Shop::default();
    let (a, b) = pipes::<PrintShop>().await;
    let _writer = Connection::<PrintShop>::builder(b).serve(Storefront::server(shop.clone())).start().unwrap();
    let writer = Connection::<PrintShop>::builder(a).start().unwrap();
    let writing = connected(Storefront::spec(), writer.channel()).unwrap();
    let catalog = CatalogClient::new(writing.client());
    let large = title(&"A".repeat(4096));
    catalog.rename(large.clone()).await.unwrap();

    let (c, d) = pipes::<Other>().await;
    let _reader = Connection::<Other>::builder(d).serve(earlier::Storefront::server(shop)).start().unwrap();
    let reader = Connection::<Other>::builder(c).start().unwrap();
    let reading = connected(earlier::Storefront::spec(), reader.channel()).unwrap();
    let client = CatalogClient::new(reading.client());

    assert_eq!(client.title().snapshot().await.unwrap(), Some(large));
}

#[tokio::test]
async fn clients_share_admission_and_explicit_close_ends_recovery() {
    let (a, b) = pipes::<PrintShop>().await;
    let server = Connection::<PrintShop>::builder(b).serve(Storefront::server(Shop::default())).start().unwrap();
    let limits = Limits { watches: 1, ..Limits::default() };
    let link = Connection::<PrintShop>::builder(a).with_limits(limits).start().unwrap();
    let session = connected(Storefront::spec(), link.channel()).unwrap();
    let one = CatalogClient::new(session.client());
    let two = CatalogClient::new(session.client());
    let mut watch = one.title().watch().await.unwrap();
    assert!(matches!(two.title().watch().await, Err(Error::Overloaded)));

    drop(server);
    assert_eq!(for_signal("link closed", link.closed()).await, Error::Disconnected);
    session.disconnected();
    session.end(Error::Unauthorized);
    assert!(matches!(for_signal("watch unauthorized", watch.next()).await, Err(Error::Unauthorized)));
    assert_eq!(two.current().await, Err(Error::Unauthorized));
}

#[tokio::test]
async fn clients_do_not_keep_the_transport_open_after_the_owner_leaves() {
    let (a, b) = pipes::<PrintShop>().await;
    let server = Connection::<PrintShop>::builder(b).serve(Storefront::server(Shop::default())).start().unwrap();
    let client = Connection::<PrintShop>::builder(a).start().unwrap();
    let session = connected(Storefront::spec(), client.channel()).unwrap();
    let catalog = CatalogClient::new(session.client());
    let mut watch = catalog.title().watch().await.unwrap();
    drop(client);
    assert_eq!(for_signal("server closed", server.closed()).await, Error::Disconnected);
    drop(session);
    assert!(matches!(for_signal("watch disconnected", watch.next()).await, Err(Error::Disconnected)));
    assert_eq!(catalog.current().await, Err(Error::Disconnected));
}

async fn frame_header(catalog: &CatalogClient, peer: &iroh::endpoint::Connection) -> u32 {
    let pending = catalog.rename(title(&"A".repeat(8192))).enqueue().unwrap();
    let (_send, mut recv) = for_signal("accepted frame stream", peer.accept_bi()).await.unwrap();
    let mut header = [0_u8; 4];
    recv.read_exact(&mut header).await.unwrap();
    drop(pending);
    u32::from_be_bytes(header)
}

#[tokio::test]
async fn an_existing_client_uses_the_replacement_links_own_send_policy() {
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let (a, b) = peers(&caller, &owner).await;
    let mut session = Session::new(Storefront::spec());
    let client = CatalogClient::new(session.client());
    let link = Connection::<PrintShop>::builder(Iroh::new(a)).with_compression(Compression::Zstd).start().unwrap();
    session.authenticated(link.channel()).unwrap();
    assert_eq!(frame_header(&client, &b).await >> 28, 8);

    session.disconnected();
    drop(link);
    let (c, d) = peers(&caller, &owner).await;
    let link = Connection::<PrintShop>::builder(Iroh::new(c)).start().unwrap();
    session.authenticated(link.channel()).unwrap();

    let plain = frame_header(&client, &d).await;
    assert_eq!(plain >> 28, 0);
    assert!(plain > 8192);
}

#[tokio::test]
async fn pinned_calls_check_the_negotiated_wire_and_end_with_the_connection() {
    let (a, b) = pipes::<PrintShop>().await;
    let link = Connection::<PrintShop>::builder(a).start().unwrap();
    let _server = Connection::<PrintShop>::builder(b).serve(Storefront::server(Shop::default())).start().unwrap();
    let pinned = |spec| rrpc::Client::new(spec, link.channel().clone());
    let wrong_side = print_shop::LabelsClient::new(pinned(Callbacks::spec()));
    assert_eq!(wrong_side.current().await, Err(Error::Unauthorized));
    let other = CatalogClient::new(pinned(earlier::Storefront::spec()));
    assert!(matches!(other.title().watch().await, Err(Error::Incompatible)));

    let catalog = CatalogClient::new(pinned(Storefront::spec()));
    let mut watch = catalog.title().watch().await.unwrap();
    link.close(Error::Unauthorized);
    assert!(matches!(for_signal("pinned watch closed", watch.next()).await, Err(Error::Unauthorized)));
    assert!(matches!(catalog.title().watch().await, Err(Error::Unauthorized)));
    assert!(matches!(catalog.rename(title("late")).enqueue(), Err(Error::Unauthorized)));
    assert_eq!(catalog.current().await, Err(Error::Unauthorized));
}

#[tokio::test]
async fn a_session_checks_the_negotiated_protocol_on_a_raw_channel() {
    let (a, peer) = pipes::<PrintShop>().await;
    let _server = Connection::<PrintShop>::builder(peer).serve(Storefront::server(Shop::default())).start().unwrap();
    let (b, _other) = pipes::<Other>().await;
    let mut session = Session::new(Storefront::spec());
    let client = CatalogClient::new(session.client());
    let original = Channel::new(a, Limits::default());
    let other = Channel::new(b, Limits::default());
    assert_eq!(session.authenticated(&other), Err(Error::Incompatible));
    assert_eq!(Session::new(Orders::spec()).authenticated(&original), Err(Error::Unauthorized));
    let pinned = print_shop::LabelsClient::new(rrpc::Client::new(Orders::spec(), original.clone()));
    assert_eq!(pinned.current().await, Err(Error::Unauthorized));
    session.authenticated(&original).unwrap();

    assert_eq!(session.authenticated(&other), Err(Error::Incompatible));
    assert_eq!(client.current().await, Ok(None));
}

#[tokio::test]
async fn two_clients_share_the_call_budget_even_when_enqueued_off_the_runtime() {
    let (a, b) = pipes::<PrintShop>().await;
    let limits = Limits { calls: 1, ..Limits::default() };
    let shop = Shop::default();
    let committed = shop.interrupt_after_commit();
    let _serving = Connection::<PrintShop>::builder(b).serve(Storefront::server(shop)).start().unwrap();
    let handle = tokio::runtime::Handle::current();
    let (link, session, pending) = std::thread::spawn(move || {
        let link = Connection::<PrintShop>::builder(a).with_limits(limits).start_on(handle).unwrap();
        let session = connected(Storefront::spec(), link.channel()).unwrap();
        let catalog = CatalogClient::new(session.client());
        let pending = catalog.rename(title("held")).enqueue().unwrap();
        (link, session, pending)
    })
    .join()
    .unwrap();
    for_signal("commit interrupted", committed).await.unwrap();

    let second = CatalogClient::new(session.client());
    assert!(matches!(second.current().enqueue(), Err(Error::Overloaded)));
    link.close(Error::Disconnected);
    assert_eq!(for_signal("pending call disconnected", pending).await, Err(Error::Disconnected));
}

#[tokio::test]
async fn pipes_keep_dispatching_both_ways_with_idle_watches_and_large_replies() {
    let (a, b) = pipes::<PrintShop>().await;
    let links =
        [a, b].map(|t| Connection::<PrintShop>::builder(t).serve(Storefront::server(Shop::default())).start().unwrap());
    let sessions = links.each_ref().map(|link| connected(Storefront::spec(), link.channel()).unwrap());
    let [a, b] = sessions.each_ref().map(|session| CatalogClient::new(session.client()));
    let mut watch = a.title().watch().await.unwrap();
    let mut idle = b.title().watch().await.unwrap();
    let long = "A".repeat(70_000);

    let (left, right) =
        tokio::try_join!(a.rename(title(&long)).into_future(), b.rename(title("B")).into_future()).unwrap();
    assert_eq!(left, Rename::Accepted(AtRevision { value: title(&long), revision: 1 }));
    assert_eq!(right, Rename::Accepted(AtRevision { value: title("B"), revision: 1 }));
    assert_eq!(b.current().await.unwrap(), Some(title("B")));
    assert!(matches!(idle.next().await,Ok(Update::Value(value)) if value==title("B")));
    assert!(matches!(watch.next().await,Ok(Update::Value(value)) if value==title(&long)));
    drop(watch);
    assert_eq!(a.current().await.unwrap(), Some(title(&long)));
}
