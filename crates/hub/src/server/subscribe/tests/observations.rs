use protocol::client::listed::Listed;
use protocol::client::subscriptions::{Subject, Subscribe, Subscribed};
use protocol::client::{CLIENT_PROTOCOL_VERSION, ClientResponse, HubFrame, HubNotice};
use protocol::model::{ConversationCache, LineCounts, RecordKey, Subagent};

use super::given::{mark, ok, start};
use crate::hub::tests::{hub_in, store_of};
use crate::hub::{ChatCache, ChatKey, WorkspaceLines};
use crate::server::tests::Connection;

#[tokio::test]
async fn the_hub_subscription_skips_workspace_and_chat_copies_and_removals() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let chat = ChatKey { workspace_id: "w".into(), chat_id: "s".into() };
    let cache = ConversationCache { held: None, worth_telling: true };
    hub.observation_read::<ChatCache>(chat.clone(), cache, 1_000).await.result().unwrap();
    hub.observation_read::<WorkspaceLines>("w".into(), LineCounts::default(), 1_000).await.result().unwrap();
    let mut client = Connection::greeted(&hub, CLIENT_PROTOCOL_VERSION).await;

    let follows = Subscribe { stop: Vec::new(), start: vec![start(1, Subject::Hub)] };
    let subscribed = ok(&mut client, 1, follows).await;
    let rev = || store_of(&hub).next_rev().unwrap();
    hub.notify(HubNotice::Workspace(hub.workspace(&"w".into()).await.unwrap()));
    hub.notify(HubNotice::Subagent(Subagent { rev: rev(), ..protocol::fixtures::subagent("a") }));
    hub.observation_gone::<WorkspaceLines>("w".into()).await.result().unwrap();
    hub.observation_gone::<ChatCache>(chat).await.result().unwrap();
    for record in [
        RecordKey::Workspace { id: "w".into() },
        RecordKey::Comment { id: "c".into() },
        RecordKey::Terminal { id: "t".into() },
        RecordKey::Subagent { chat_id: "s".into(), subagent: "a".into() },
    ] {
        hub.notify(HubNotice::Removed { record, rev: rev() });
    }
    mark(&hub, &mut client).await;

    assert_eq!(subscribed, ClientResponse::Subscribed(Subscribed::default()));
    let [
        HubFrame::Listed { subscription_id: 1, listed: Listed::Hub(records) },
        HubFrame::Notice { subscription_id: 1, notice: HubNotice::NewWorkspaceDraft(_) },
    ] = client.sent.as_slice()
    else {
        panic!("{:?}", client.sent)
    };
    assert!(records.observations.is_empty(), "{:?}", records.observations);
}
