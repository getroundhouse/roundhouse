#![cfg(test)]

mod disk;
mod duplex;
mod print;
mod queue;
mod setup;
mod shop;

use std::net::{Ipv4Addr, SocketAddr};

use iroh::endpoint::{Connection, presets};
use iroh::{Endpoint, EndpointAddr};
use print_shop::{ALPN, CatalogClient, LabelsClient, PrintShop, Rename, Storefront, connection};
use rrpc::{Error, Reply, Update};
use rrpc_runtime::{Connection as Link, Limits, Server};
use shop::{Shop, title};

async fn endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal).alpns(vec![ALPN.to_vec()]).bind().await.unwrap()
}

async fn pair(caller: &Endpoint, owner: &Endpoint, shop: Shop, limits: Limits) -> (Connection, Link<PrintShop>) {
    let (a, b) = peers(caller, owner).await;
    let serving = connection(b).with_limits(limits).serve(Storefront::server(shop)).start().unwrap();
    (a, serving)
}

async fn peers(caller: &Endpoint, owner: &Endpoint) -> (Connection, Connection) {
    let port = owner.bound_sockets().into_iter().find(SocketAddr::is_ipv4).unwrap().port();
    let address = EndpointAddr::new(owner.id()).with_ip_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
    let (a, b) = tokio::join!(caller.connect(address, ALPN), async { owner.accept().await.unwrap().await.unwrap() });
    (a.unwrap(), b)
}

#[tokio::test]
async fn a_lost_rename_reply_replays_its_own_value_without_regressing_a_paged_watch() {
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let limits = Limits { page_bytes: 2, ..Limits::default() };
    let shop = Shop::default();
    let (conn, _serving) = pair(&caller, &owner, shop.clone(), limits).await;
    let mut link = connection(conn.clone()).with_limits(limits).start().unwrap();
    let client = link.client::<Storefront>().unwrap();
    let catalog = CatalogClient::new(client.clone());
    let labels = LabelsClient::new(client);
    let mut watch = catalog.titles().watch().await.unwrap();
    assert!(watch.initial.is_empty());

    let prepared = catalog.prepare_rename(title("Alpha")).unwrap();
    let committed = shop.interrupt_after_commit().await;
    let (interrupted, ()) = tokio::join!(prepared.send_on(&catalog).into_future(), async {
        committed.await.unwrap();
        conn.close(0u32.into(), b"drop reply");
    });
    assert_eq!(interrupted, Err(Error::Disconnected));
    let (another, _serving) = pair(&caller, &owner, shop.clone(), limits).await;
    link.replace(connection(another).with_limits(limits)).unwrap();
    loop {
        if let Update::Replace(list) = watch.next().await.unwrap() {
            assert_eq!(list, [title("Alpha")]);
            break;
        }
    }
    let beta = catalog.rename(title("Beta")).with_reply().await.unwrap();
    assert_eq!(beta.revision, Some(2));
    assert!(matches!(watch.next().await.unwrap(), Update::Value(value) if value == title("Beta")));
    assert_eq!(watch.through(), 2);
    let (new_connection, _serving) = pair(&caller, &owner, shop.clone(), limits).await;
    link.replace(connection(new_connection).with_limits(limits)).unwrap();

    assert!(matches!(watch.next().await.unwrap(), Update::Replace(list) if list == vec![title("Beta")]));
    assert_eq!(watch.through(), 2);

    let replay = prepared.send_on(&catalog).with_reply().await.unwrap();
    assert_eq!(replay, Reply::committed(Rename::Accepted(title("Alpha")), 1));
    assert_eq!(catalog.current().await.unwrap(), title("Beta"));
    assert_eq!(catalog.titles().at_least(1).snapshot().await.unwrap(), [title("Beta")]);
    let changed = catalog.prepare_rename_with(prepared.id().clone(), title("Gamma")).unwrap();
    assert_eq!(changed.send_on(&catalog).await, Err(Error::Conflict));
    let independent = labels.prepare_rename_with(prepared.id().clone(), title("Label")).unwrap();
    assert_eq!(independent.send_on(&labels).await.unwrap(), Rename::Accepted(title("Label")));
    assert_eq!(catalog.current().await.unwrap(), title("Beta"));
    shop.revoke().await;
    assert_eq!(prepared.send_on(&catalog).await, Err(Error::Unauthorized));
}

#[test]
fn a_direction_includes_every_service_method() {
    let spec = Storefront::spec();
    assert_eq!(spec.direction, "Storefront");
    let names: Vec<_> = spec.methods.iter().map(|m| m.name).collect();
    assert_eq!(names, ["Catalog.rename", "Catalog.current", "Catalog.titles", "Labels.rename"]);
}

#[rrpc::message]
struct Old {
    #[n(1)]
    label: String,
}

#[rrpc::message(transparent)]
struct Id(u64);

#[rrpc::message]
struct New {
    #[n(2)]
    tag: Option<Id>,
    #[n(1)]
    renamed: String,
}

#[test]
fn a_nested_number_survives_a_rename_and_an_optional_addition() {
    let added = vec![New { tag: Some(Id(7)), renamed: String::from("poster") }];
    let old: Vec<Old> = rrpc::decode(&rrpc::encode(added).unwrap()).unwrap();
    assert_eq!(old[0].label, "poster");
    let current: Vec<New> = rrpc::decode(&rrpc::encode(old).unwrap()).unwrap();
    assert_eq!(current[0].renamed, "poster");
    assert!(current[0].tag.is_none());
    assert_eq!(rrpc::encode(title("a")).unwrap(), [0xa1, 1, 0x61, b'a']);
}

#[tokio::test]
async fn pipes_keep_dispatching_both_ways_with_idle_watches_and_large_replies() {
    use rrpc_runtime::Session;
    use rrpc_stdio::{Side, negotiate};
    use tokio::io::{duplex, split};

    let (a, b) = duplex(512);
    let (ar, aw) = split(a);
    let (br, bw) = split(b);
    let limits = Limits::default();
    let server = || Server::new(Storefront::server(Shop::default()), limits);
    let (a, b) = tokio::try_join!(
        negotiate(ar, aw, Side::Initiator, vec![1], server(), limits),
        negotiate(br, bw, Side::Responder, vec![2], server(), limits)
    )
    .unwrap();
    let clients = [a, b].map(|t| CatalogClient::new(Storefront::client(Session::new(t, limits))));
    let [a, b] = clients;
    let mut watch = a.titles().watch().await.unwrap();
    let mut idle = b.titles().watch().await.unwrap();
    let long = "A".repeat(70_000);

    let (left, right) =
        tokio::try_join!(a.rename(title(&long)).into_future(), b.rename(title("B")).into_future()).unwrap();
    assert_eq!(left, Rename::Accepted(title(&long)));
    assert_eq!(right, Rename::Accepted(title("B")));
    assert_eq!(b.current().await.unwrap(), title("B"));
    assert!(matches!(idle.next().await,Ok(Update::Value(value)) if value==title("B")));
    assert!(matches!(watch.next().await,Ok(Update::Value(value)) if value==title(&long)));
    drop(watch);
    assert_eq!(a.current().await.unwrap(), title(&long));
}

#[tokio::test]
async fn two_readers_share_the_applied_catalog_and_a_slow_reader_skips_intermediate_titles() {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use rrpc_runtime::Session;
    use rrpc_views::ViewExt;

    let limits = Limits { watches: 1, ..Limits::default() };
    let server = Server::new(Storefront::server(Shop::default()), limits);
    let session = Session::new(print::Loopback(server), limits);
    let catalog = CatalogClient::new(Storefront::client(session));
    let (view, driver) = catalog.titles().view().await.unwrap();
    let slow = view.clone();
    let original = view.current().unwrap().unwrap();
    assert!(original.value.is_empty());

    let receipt = catalog.rename(title("Alpha")).with_reply().await.unwrap();
    let revision = receipt.revision.unwrap();
    assert_eq!(view.wait_through(revision, Instant::now()), Err(Error::Timeout));
    assert_eq!(catalog.current().await.unwrap(), title("Alpha"));
    let running = tokio::spawn(driver);
    let applied = async |revision| {
        let reader = view.clone();
        tokio::task::spawn_blocking(move || reader.wait_through(revision, Instant::now() + Duration::from_secs(2)))
            .await
            .unwrap()
            .unwrap()
    };
    assert_eq!(*applied(revision).await, [title("Alpha")]);

    for name in ["Beta", "Gamma"] {
        let revision = catalog.rename(title(name)).with_reply().await.unwrap().revision.unwrap();
        assert_eq!(*applied(revision).await, [title(name)]);
    }

    slow.changed().try_recv().unwrap();
    assert!(slow.changed().is_empty());
    let last = slow.current().unwrap().unwrap();
    assert!(last.fresh);
    assert_eq!(last.through, 3);
    assert_eq!(*last.value, [title("Gamma")]);
    assert!(Arc::ptr_eq(&last.value, &view.current().unwrap().unwrap().value));
    assert!(original.value.is_empty());
    drop((slow, view));
    tokio::time::timeout(Duration::from_secs(2), running).await.unwrap().unwrap();
}
