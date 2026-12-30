use protocol::client::chat_lists::WorkspaceIndex;
use protocol::client::chat_references::Reference;
use protocol::client::v7::ClientToHub;
use protocol::model::ChatId;
use rrpc::{Delivery, Error, Opening, Result, Task};
use waiting::thread::wait;

use crate::Hub;
use crate::client::list_watch_tests::Feed;
use crate::client::queries::{control_pipe, schedule};

type Updates = flume::Sender<Result<Delivery>>;
struct Chips(flume::Sender<(&'static str, Updates)>);

impl rrpc::Link for Chips {
    fn enqueue(&self, _: rrpc::Request) -> Result<rrpc::Pending<Vec<u8>>> {
        Err(Error::Unsupported)
    }

    fn exchange(&self, request: rrpc::Request) -> Task<'_, Opening> {
        Box::pin(async move {
            let initial = match request.method.name {
                "Chats.reference" => {
                    let (id,): (ChatId,) = rrpc::decode(&request.input)?;
                    assert_eq!(id.as_str(), "other");
                    rrpc::encode(Reference::Found(protocol::fixtures::chat_reference("other")))?
                }
                "Workspaces.list" => {
                    let mut row = protocol::fixtures::workspace_row("w");
                    row.activity.working = 1;
                    rrpc::encode(WorkspaceIndex { workspaces: vec![row.into()] })?
                }
                _ => return Err(Error::Unsupported),
            };
            let (updates, stream) = flume::bounded(1);
            self.0.send((request.method.name, updates)).unwrap();
            Ok(Opening::Accepted { initial, through: 0, next: Some(Box::new(Feed(stream))) })
        })
    }
}

#[test]
fn visible_links_share_chat_watches_and_use_the_directory() {
    let (client, _control) = control_pipe("phone");
    let (opened, reads) = flume::unbounded();
    client.use_client_seven(ClientToHub::client(Chips(opened)), schedule).unwrap();
    let hub = Hub::caught_up_on(&client);
    let feed = hub.records().unwrap();
    let sidebar = hub.records().unwrap();
    let (name, index) = reads.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(name, "Workspaces.list");
    let first = feed.chips().view();
    let second = feed.chips().view();
    let id = ChatId::from("other");
    first.show_chats(vec![id.clone()]);
    second.show_chats(vec![id.clone()]);

    let (name, chat) = reads.recv_timeout(waiting::LIMIT).unwrap();
    assert_eq!(name, "Chats.reference");
    wait("both links", || {
        let now = feed.snapshot();
        now.chat_reference(&id).is_some()
            && sidebar.snapshot().workspace(&"w".into()).is_some_and(|row| row.activity.working == 1)
    });
    drop(first);
    drop(sidebar);
    let missing = rrpc::encode(Reference::Missing(id.clone())).unwrap();
    chat.send(Ok(Delivery::Value(missing, 1))).unwrap();
    wait("the remaining link to see the deletion", || feed.snapshot().chat_missing(&id));
    assert!(reads.is_empty(), "both views share one read, as do the sidebar and the chip");
    assert!(!index.is_disconnected());
    drop(second);
    wait("the last view to release the chat", || chat.is_disconnected());
    wait("the links to leave the snapshot", || {
        let now = feed.snapshot();
        !now.chat_missing(&id) && now.workspace(&"w".into()).is_some()
    });
}
