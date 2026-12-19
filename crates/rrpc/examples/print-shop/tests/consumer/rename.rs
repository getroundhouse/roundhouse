use iroh::Endpoint;
use iroh::endpoint::Connection;
use print_shop::{CatalogClient, PrintShop, Rename, Storefront, connection};
use rrpc::{AtRevision, Error, Update};
use rrpc_runtime::{Connection as Link, Limits, Server};

use super::shop::{Shop, title};
use super::transport::{Loopback, endpoint, local, peers};

#[tokio::test]
async fn only_a_successful_rename_has_a_revision() {
    let catalog = CatalogClient::new(Storefront::client(local(Storefront::server(Shop::default()))));
    assert_eq!(catalog.rename(title("  ")).await, Ok(Rename::Empty));
    assert_eq!(catalog.current().await, Ok(None));
    let Rename::Accepted(saved) = catalog.rename(title("Alpha")).await.unwrap() else { panic!() };
    assert_eq!(saved, AtRevision { value: title("Alpha"), revision: 1 });
    assert_eq!(catalog.title().at_least(saved.revision).snapshot().await.unwrap(), Some(saved.value));
}

#[tokio::test]
async fn after_a_lost_reply_the_watch_picks_up_another_edit_without_replaying_the_rename() {
    let (caller, owner) = tokio::join!(endpoint(), endpoint());
    let shop = Shop::default();
    let (conn, _serving) = pair(&caller, &owner, shop.clone()).await;
    let mut link = connection(conn.clone()).start().unwrap();
    let catalog = CatalogClient::new(link.client::<Storefront>().unwrap());
    let mut watch = catalog.title().watch().await.unwrap();
    assert!(watch.initial.is_none());

    let committed = shop.interrupt_after_commit();
    let (interrupted, ()) = tokio::join!(catalog.rename(title("Alpha")).into_future(), async {
        committed.await.unwrap();
        conn.close(0u32.into(), b"drop reply");
    });
    assert_eq!(interrupted, Err(Error::Disconnected));

    let other = CatalogClient::new(Storefront::client(local(Storefront::server(shop.clone()))));
    assert_eq!(other.current().await.unwrap(), Some(title("Alpha")));
    let Rename::Accepted(beta) = other.rename(title("Beta")).await.unwrap() else { panic!() };
    assert_eq!(beta.revision, 2);

    let (another, _serving) = pair(&caller, &owner, shop).await;
    link.replace(connection(another)).unwrap();
    loop {
        if let Update::Replace(latest) = watch.next().await.unwrap() {
            assert_eq!(latest, Some(beta.value));
            break;
        }
    }
    assert_eq!(watch.through(), beta.revision);
    let Rename::Accepted(gamma) = catalog.rename(title("Gamma")).await.unwrap() else { panic!() };
    assert_eq!(gamma.revision, 3);
    assert!(matches!(watch.next().await.unwrap(), Update::Value(value) if value == gamma.value));
}

async fn pair(caller: &Endpoint, owner: &Endpoint, shop: Shop) -> (Connection, Link<PrintShop>) {
    let (a, b) = peers(caller, owner).await;
    let serving = connection(b).serve(Storefront::server(shop)).start().unwrap();
    (a, serving)
}

#[tokio::test]
async fn two_readers_share_the_applied_catalog_and_a_slow_reader_skips_intermediate_titles() {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use rrpc_runtime::Session;
    use rrpc_views::ViewExt;

    let limits = Limits { watches: 1, ..Limits::default() };
    let server = Server::new(Storefront::server(Shop::default()), limits);
    let session = Session::new(Loopback(server), limits);
    let catalog = CatalogClient::new(Storefront::client(session));
    let (view, driver) = catalog.title().view().await.unwrap();
    let slow = view.clone();
    let original = view.current().unwrap().unwrap();
    assert!(original.value.is_none());

    let Rename::Accepted(committed) = catalog.rename(title("Alpha")).await.unwrap() else { panic!() };
    let revision = committed.revision;
    assert_eq!(view.wait_through(revision, Instant::now()), Err(Error::Timeout));
    assert_eq!(catalog.current().await.unwrap(), Some(title("Alpha")));
    let running = tokio::spawn(driver);
    let applied = async |revision| {
        let reader = view.clone();
        tokio::task::spawn_blocking(move || reader.wait_through(revision, Instant::now() + Duration::from_secs(2)))
            .await
            .unwrap()
            .unwrap()
    };
    assert_eq!(*applied(revision).await, Some(title("Alpha")));

    for name in ["Beta", "Gamma"] {
        let Rename::Accepted(committed) = catalog.rename(title(name)).await.unwrap() else { panic!() };
        assert_eq!(*applied(committed.revision).await, Some(title(name)));
    }

    slow.changed().try_recv().unwrap();
    assert!(slow.changed().is_empty());
    let last = slow.current().unwrap().unwrap();
    assert!(last.fresh);
    assert_eq!(last.through, 3);
    assert_eq!(*last.value, Some(title("Gamma")));
    assert!(Arc::ptr_eq(&last.value, &view.current().unwrap().unwrap().value));
    assert!(original.value.is_none());
    drop((slow, view));
    tokio::time::timeout(Duration::from_secs(2), running).await.unwrap().unwrap();
}
