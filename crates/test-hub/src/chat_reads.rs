use client_core::Connection;
use protocol::client::background::BackgroundWork;
use protocol::client::chat_controls::{ChatControlState, ChatControlsClient};
use protocol::client::chats::{ChatMeta, ChatsClient};
use protocol::client::prompts::PromptsClient;
use protocol::client::queue::Queue;
use protocol::client::reader::{Body, Document};
use protocol::client::transcripts::TranscriptsClient;
use protocol::client::window::{Filter, Window};
use protocol::model::{ApprovalId, ChatId};

use crate::{TestHub, runtime};

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
impl TestHub {
    pub(crate) fn client<C: From<rrpc::Client>>(&self) -> C {
        self.hub.seven_for_test(crate::wire::CLIENT_KEY, runtime::handle()).into()
    }

    pub fn controls(&self, id: &ChatId) -> ChatControlState {
        runtime::block_on(self.client::<ChatControlsClient>().state(id.clone()).snapshot()).unwrap()
    }

    pub fn meta(&self, id: &ChatId) -> ChatMeta {
        runtime::block_on(self.client::<ChatsClient>().meta(id.clone()).snapshot()).unwrap()
    }

    pub fn background(&self, id: &ChatId) -> BackgroundWork {
        runtime::block_on(self.client::<ChatsClient>().background(id.clone()).snapshot()).unwrap()
    }

    pub fn queue(&self, id: &ChatId) -> Queue {
        runtime::block_on(self.client::<PromptsClient>().queue(id.clone(), None).snapshot()).unwrap()
    }

    pub fn open_approvals(&self, id: &ChatId) -> Vec<ApprovalId> {
        runtime::block_on(waiting::task::for_signal("the open approvals", approvals(self.client(), id.clone())))
            .unwrap()
    }
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn listed_chat(client: &Connection, id: &ChatId) -> ChatControlState {
    client.snapshot(|api: ChatControlsClient| api.state(id.clone()).snapshot()).unwrap()
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn chat_meta(client: &Connection, id: &ChatId) -> ChatMeta {
    client.snapshot(|api: ChatsClient| api.meta(id.clone()).snapshot()).unwrap()
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn background(client: &Connection, id: &ChatId) -> BackgroundWork {
    client.snapshot(|api: ChatsClient| api.background(id.clone()).snapshot()).unwrap()
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn queue(client: &Connection, id: &ChatId) -> Queue {
    client.snapshot(|api: PromptsClient| api.queue(id.clone(), None).snapshot()).unwrap()
}

#[expect(clippy::unwrap_used, reason = "a fixture must have a connected hub")]
pub fn open_approvals(client: &Connection, id: &ChatId) -> Vec<ApprovalId> {
    client.snapshot(|api| approvals(api, id.clone())).unwrap()
}

async fn approvals(api: TranscriptsClient, chat: ChatId) -> rrpc::Result<Vec<ApprovalId>> {
    let window = Window::Latest { count: 1, filter: Filter::Conversation };
    let mut feed = api.follow(Document { chat, child: None }, window).watch().await?;
    loop {
        if let rrpc::Update::Value(delta) = feed.next().await?
            && let Some(waiting) = delta.waiting
        {
            return Ok(waiting
                .requests
                .into_iter()
                .map(|item| {
                    let Body::ApprovalRequested { approval_id, .. } = item.body else { panic!("expected an approval") };
                    approval_id
                })
                .collect());
        }
    }
}
