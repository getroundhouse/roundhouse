use protocol::client::chats::ChatRefusal;
use protocol::client::voice::{ActiveConversations, Voice};
use protocol::model::{ChatId, ClientDevice, Ending, MessageId, SpokenThrough};
use rrpc::{Context, Feed, HandlerResult};

use super::rpc::Service;
use crate::store::{Store, View};

impl Voice for Service {
    async fn active(&self, cx: Context) -> rrpc::Result<Feed<ActiveConversations, ActiveConversations>> {
        self.watch_rows(cx, View::Conversations, Store::active_conversations, super::watch_rows::replacement).await
    }

    async fn start(&self, cx: Context, id: ChatId) -> HandlerResult<Result<(), ChatRefusal>> {
        self.edit_chat(cx, async {
            let device = self.speaker();
            self.hub.scheduler(&id).await?.change(move |store, chat| store.start_conversation(chat, &device)).await?;
            Ok(())
        })
        .await
    }

    async fn end(&self, cx: Context, id: ChatId) -> HandlerResult<Result<(), ChatRefusal>> {
        self.edit_chat(cx, async {
            self.hub.scheduler(&id).await?.change(Store::end_conversation).await?;
            Ok(())
        })
        .await
    }

    async fn heard(
        &self,
        cx: Context,
        id: ChatId,
        message: MessageId,
        ending: Ending,
    ) -> HandlerResult<Result<(), ChatRefusal>> {
        self.edit_chat(cx, async {
            let chat = self.hub.scheduler(&id).await?;
            let device = self.speaker();
            chat.change(move |store, chat| store.reply_ended(chat, Some(&device), &message, ending)).await?;
            Ok(())
        })
        .await
    }

    async fn speaking(
        &self,
        cx: Context,
        id: ChatId,
        through: SpokenThrough,
    ) -> HandlerResult<Result<(), ChatRefusal>> {
        self.edit_chat(cx, async {
            let chat = self.hub.scheduler(&id).await?;
            let device = self.speaker();
            // The registry drops this connection's sender on disconnect, even if the device reconnects.
            let closed = self.access.revoked().clone();
            chat.change(move |store, chat| store.read_out(chat, Some(&device), through, closed)).await?;
            Ok(())
        })
        .await
    }
}
impl Service {
    fn speaker(&self) -> ClientDevice {
        self.link.as_ref().map_or_else(
            || ClientDevice { id: self.access.key.clone(), name: String::new() },
            |link| link.device().clone(),
        )
    }
}
#[cfg(test)]
mod tests {
    use protocol::client::voice::{VoiceChat, VoiceClient};
    use protocol::model::ClientDevice;
    use rrpc::{Error, Update};
    use waiting::task::for_signal;

    use crate::hub::tests::hub_in;
    use crate::server::tests::{Pause, application_session, revocable_service};
    use crate::store::tests::new_chat;
    use crate::store::{Creation, Schedule};

    #[tokio::test]
    async fn the_voice_follows_only_conversations_even_when_closed_without_admitting_a_chat() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = hub.updates.clients.connection();
        let (service, revoke) = revocable_service(hub.clone(), &client);
        let connection = application_session(service, None);
        let api = VoiceClient::new(connection.client());
        let store = hub.store();
        store.create_chat(&new_chat("typing", "w"), Creation::Seed).unwrap();
        let mut chat = Schedule::new("s".into());
        let mut watch = api.active().watch().await.unwrap();
        assert!(watch.initial.chats.is_empty());
        let device = |name: &str| ClientDevice { id: name.into(), name: name.into() };
        for (name, closing) in [("mac", None), ("phone", None), ("phone", Some(true)), ("phone", Some(false))] {
            let speaker = device(name);
            if let Some(closed) = closing {
                store.change_closed(&mut chat, closed, false).unwrap();
            } else {
                store.start_conversation(&mut chat, &speaker).unwrap();
            }
            store.publishes(&mut chat);
            let Update::Value(value) = for_signal("conversation ownership", watch.next()).await.unwrap() else {
                panic!("expected the new conversations");
            };
            assert_eq!(
                value.chats,
                [VoiceChat { id: chat.id.clone(), device: speaker.id, closed: closing == Some(true) }]
            );
            assert_eq!(api.active().snapshot().await.unwrap(), value);
        }
        store.end_conversation(&mut chat).unwrap();
        store.publishes(&mut chat);
        let Update::Value(value) = for_signal("the conversation ending", watch.next()).await.unwrap() else {
            panic!("expected the conversation to disappear");
        };
        assert!(value.chats.is_empty());
        assert!(!hub.has_scheduler(&chat.id));
        assert!(!hub.has_scheduler(&"typing".into()));
        revoke.send_replace(true);
        assert!(matches!(for_signal("revocation", watch.next()).await, Err(Error::Unauthorized)));
    }

    #[tokio::test]
    async fn a_handoff_during_opening_does_not_leave_the_previous_device_speaking() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let store = hub.store();
        let mut chat = Schedule::new("s".into());
        // The test transport pauses after the first hundred bytes.
        let first = ClientDevice { id: "a".repeat(128).into(), name: "Mac".into() };
        store.start_conversation(&mut chat, &first).unwrap();
        let client = hub.updates.clients.connection();
        let (service, _revoke) = revocable_service(hub.clone(), &client);
        let pause = std::sync::Arc::new(Pause::default());
        let connection = application_session(service, Some(pause.clone()));
        let api = VoiceClient::new(connection.client());
        let opening = tokio::spawn(api.active().watch());
        for_signal("conversation delivery", pause.started.notified()).await;
        let next = ClientDevice { id: "phone".into(), name: "Phone".into() };
        store.start_conversation(&mut chat, &next).unwrap();
        store.publishes(&mut chat);
        pause.resume.notify_one();
        let mut watch = opening.await.unwrap().unwrap();
        assert_eq!(watch.initial.chats[0].device, first.id);
        let Update::Value(value) = for_signal("the new device", watch.next()).await.unwrap() else {
            panic!("expected the new speaker");
        };
        assert_eq!(value.chats[0].device, next.id);
    }
}
