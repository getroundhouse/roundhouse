//! The host owns a session. The counter keeps its catalog client and one watch across a shop restart.

use print_shop::{CatalogClient, PrintShop, Rename, Storefront};
use rrpc::{Error, Result, Update};
use rrpc_runtime::{Connection, Session};
use waiting::task::for_signal;

use super::duplex::pipes;
use super::shop::{Shop, title};

#[tokio::test]
async fn the_counter_keeps_one_client_when_the_shop_restarts() -> Result<()> {
    let mut session = Session::new(Storefront::spec());
    let catalog = CatalogClient::new(session.client());
    let connections = open_shop(&mut session).await?;

    assert_eq!(catalog.current().await?, None);
    let mut titles = catalog.title().watch().await?;
    assert_eq!(titles.initial, None);
    assert_eq!(catalog.rename(title(" ")).await?, Rename::Empty);
    assert!(matches!(catalog.rename(title("Atlas")).await?, Rename::Accepted(_)));
    let update = for_signal("the new title", titles.next()).await?;
    assert!(matches!(update, Update::Value(name) if name == title("Atlas")));
    assert_eq!(titles.through(), 1);

    session.disconnected();
    drop(connections);
    assert!(matches!(catalog.rename(title("Offline")).enqueue(), Err(Error::Disconnected)));

    // A new shop process has an empty catalog at revision zero.
    let _connections = open_shop(&mut session).await?;
    let baseline = for_signal("the restarted shop's catalog", titles.next()).await?;
    assert!(matches!(baseline, Update::Replace(None)));
    assert_eq!(titles.through(), 0);
    assert_eq!(catalog.current().await?, None);
    Ok(())
}

async fn open_shop(session: &mut Session) -> Result<(Connection<PrintShop>, Connection<PrintShop>)> {
    // These trusted pipes negotiate the profile with the same peer identities on each dial.
    let (counter, shop) = pipes::<PrintShop>().await;
    let server = Connection::<PrintShop>::builder(shop).serve(Storefront::server(Shop::default())).start()?;
    let link = Connection::<PrintShop>::builder(counter).start()?;
    session.authenticated(link.channel())?;
    Ok((link, server))
}
