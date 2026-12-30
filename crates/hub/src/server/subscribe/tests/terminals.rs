use protocol::client::CLIENT_PROTOCOL_VERSION;
use protocol::client::subscriptions::{Subject, Subscribe};

use super::given::{ok, start};
use crate::hub::{Followed, TerminalWorker};
use crate::server::tests::{Connection, WAIT};

/// What a worker sends of its screen goes by this, in `hub/terminals/screens.rs`.
#[tokio::test]
async fn a_terminal_is_followed_until_the_last_connection_stops_or_ends() {
    let dir = tempfile::tempdir().unwrap();
    let given = TerminalWorker::with_terminal(dir.path()).await;
    let (mut ending, mut stopping) = (
        Connection::greeted(&given.hub, CLIENT_PROTOCOL_VERSION).await,
        Connection::greeted(&given.hub, CLIENT_PROTOCOL_VERSION).await,
    );
    let followed = || given.hub.followed(&Followed::Terminal("t".into()));
    let follows = || Subscribe { stop: Vec::new(), start: vec![start(7, Subject::Terminal { id: "t".into() })] };
    ok(&mut ending, 1, follows()).await;
    ok(&mut stopping, 1, follows()).await;

    ok(&mut stopping, 2, Subscribe { stop: vec![7], start: Vec::new() }).await;
    assert!(followed(), "the other still follows it");
    drop(ending);

    waiting::task::until(WAIT, "the connection's end to stop following t", || !followed()).await;
}
