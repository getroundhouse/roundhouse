use protocol::client::subscriptions::{Subject, Subscription};
use protocol::client::{ClientResponse, HubFrame, HubNotice, Outcome, Request};
use protocol::model::NewWorkspaceDraft;

use crate::hub::Hub;
use crate::server::tests::Connection;

pub(super) async fn ok(connection: &mut Connection, id: u64, request: impl Request) -> ClientResponse {
    match connection.reply(id, &request.into_request()).await {
        Outcome::Response(response) => response,
        Outcome::Error(error) => panic!("call {id}: {error:?}"),
    }
}

pub(super) fn start(subscription_id: u64, subject: Subject) -> Subscription {
    Subscription::new(subscription_id, subject)
}

/// Once the marker arrives the client has read every earlier notice on its hub subscription.
pub(super) async fn mark(hub: &Hub, client: &mut Connection) {
    let rev = crate::hub::tests::store_of(hub).next_rev().unwrap();
    let marker = HubNotice::NewWorkspaceDraft(NewWorkspaceDraft { rev, ..NewWorkspaceDraft::default() });
    hub.notify(marker.clone());
    let at_the_marker = |sent: &[HubFrame]| {
        sent.iter().any(|frame| matches!(frame, HubFrame::Notice { notice, .. } if *notice == marker))
    };
    client.until("the marker", at_the_marker).await;
}
