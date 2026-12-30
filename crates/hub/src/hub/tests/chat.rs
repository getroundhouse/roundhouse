use std::sync::Arc;

use protocol::client::chats::ChatsClient;
use protocol::client::reader::Document;
use protocol::client::transcripts::TranscriptsClient;
use protocol::client::window::{Delta, SentPrompt, Snapshot, Window};
use protocol::model::ChatId;
use rrpc::{Update, Watch};
use waiting::task::for_signal;

use crate::hub::Hub;

pub(crate) fn chats(hub: &Arc<Hub>) -> ChatsClient {
    ChatsClient::new(hub.seven_for_test("test", tokio::runtime::Handle::current()))
}

pub(crate) async fn until_chat<T: rrpc::Message>(watch: &mut Watch<T, T>, shown: impl Fn(&T) -> bool) -> T {
    for_signal("the chat to change", async {
        loop {
            if let Update::Value(chat) | Update::Replace(chat) = watch.next().await.unwrap()
                && shown(&chat)
            {
                return chat;
            }
        }
    })
    .await
}

pub(crate) async fn transcript(client: rrpc::Client, id: &ChatId) -> Watch<Snapshot, Delta> {
    let document = Document { chat: id.clone(), child: None };
    TranscriptsClient::new(client).follow(document, Window::LATEST).watch().await.unwrap()
}

pub(crate) async fn until_sent(
    watch: &mut Watch<Snapshot, Delta>,
    shown: impl Fn(&[SentPrompt]) -> bool,
) -> Vec<SentPrompt> {
    for_signal("the transcript to show the outstanding prompts", async {
        loop {
            if let Update::Value(delta) = watch.next().await.unwrap()
                && let Some(waiting) = delta.waiting
                && shown(&waiting.sent)
            {
                return waiting.sent;
            }
        }
    })
    .await
}
