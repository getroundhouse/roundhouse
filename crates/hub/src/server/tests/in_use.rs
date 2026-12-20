use protocol::client::admin::ClientInUse;
use protocol::client::{CLIENT_PROTOCOL_VERSION, ClientRequest, ClientResponse, ReplyOutcome};

use super::{Connection, WAIT};
use crate::hub::tests::hub_in;

fn in_use(in_use: bool) -> ClientRequest {
    ClientRequest::ClientInUse(ClientInUse { in_use })
}

/// What a hub that updates itself waits on. A client that never says, such as the command line, is in use for as long
/// as it's connected.
#[tokio::test]
async fn a_connection_is_in_use_until_its_client_says_otherwise_and_no_longer_once_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut connection = Connection::greeted(&hub, CLIENT_PROTOCOL_VERSION).await;
    let at_first = hub.updates.clients.none();

    let said_not = connection.reply(1, &in_use(false)).await;
    let not = hub.updates.clients.none();
    connection.reply(2, &in_use(true)).await;
    let again = hub.updates.clients.none();
    drop(connection);

    assert!(matches!(said_not, ReplyOutcome::Response(ClientResponse::Ok)), "{said_not:?}");
    assert_eq!((at_first, not, again), (false, true, false), "none in use, at first, said not, and said again");
    waiting::task::until(WAIT, "the connection that ended still counted", || hub.updates.clients.none()).await;
}
