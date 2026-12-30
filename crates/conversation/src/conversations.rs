//! Every chat's conversation on one hub, on this device, whichever chats an app is showing, so a conversation goes on
//! while its chat isn't showing. An app connected to several hubs has one for each.

use std::collections::HashMap;
use std::sync::Arc;

use client_core::conversation::Conversation;
use client_core::{Hub, Reply};
use protocol::client::voice::ActiveConversations;
use protocol::model::ChatId;

use crate::Voices;

pub struct Conversations {
    hub: Hub,
    active: Arc<ActiveConversations>,
    /// Wherever its conversation is, so its bar can say where.
    chats: HashMap<ChatId, Conversation>,
    tell: flume::Sender<()>,
    changed: flume::Receiver<()>,
}

impl Conversations {
    pub fn new(hub: Hub) -> Self {
        let (tell, changed) = flume::bounded(1);
        Self { hub, active: Arc::default(), chats: HashMap::new(), tell, changed }
    }

    pub fn follow(&mut self, active: Arc<ActiveConversations>, voices: &Voices) {
        let mut previous = std::mem::take(&mut self.chats);
        for chat in &active.chats {
            let mut conversation = previous.remove(&chat.id).unwrap_or_else(|| Conversation::new(chat.id.clone()));
            conversation.follow(&self.hub, chat, || voices.voice(), &self.tell);
            self.chats.insert(chat.id.clone(), conversation);
        }
        self.active = active;
    }

    pub fn get(&self, chat: &ChatId) -> Option<&Conversation> {
        self.chats.get(chat)
    }

    /// Ends the conversation in `chat`, as typing, Type and ✕ do, telling the hub how far the voice got first.
    /// `None` with nothing to end. When the hub refuses, the app says why and calls [`Self::refused`].
    pub fn end(&mut self, chat: &ChatId) -> Option<Reply<()>> {
        let conversation = self.chats.get_mut(chat)?;
        Some(conversation.end(&self.hub))
    }

    /// The person started talking in `chat`, until [`Self::let_go`].
    pub fn talk(&mut self, chat: &ChatId) {
        if let Some(conversation) = self.chats.get_mut(chat) {
            conversation.talk();
        }
    }

    /// The person stopped talking in `chat`, having `sent` what they said, or dropped it. An end asked for meanwhile
    /// starts now.
    pub fn let_go(&mut self, chat: &ChatId, sent: bool) {
        if let Some(conversation) = self.chats.get_mut(chat) {
            conversation.let_go(&self.hub, sent);
        }
    }

    /// The mode is still on, so the conversation carries on, read out with `voices` again while it's here.
    pub fn refused(&mut self, id: &ChatId, voices: &Voices) {
        let Some(chat) = self.active.chats.iter().find(|chat| chat.id == *id) else { return };
        let Some(conversation) = self.chats.get_mut(id) else { return };
        conversation.refused();
        conversation.follow(&self.hub, chat, || voices.voice(), &self.tell);
    }

    /// Whether a conversation's voice is speaking on this device, in any chat.
    pub fn speaking_here(&self) -> bool {
        self.chats.values().any(Conversation::reading)
    }

    /// Stops every conversation's voice on this device, as Escape stops one, so another voice can speak.
    pub fn stop_voices_here(&self) {
        self.chats.values().filter(|conversation| conversation.reading()).for_each(Conversation::stop_voice);
    }

    /// Says that what a conversation here is reading changed. It holds one signal at a time.
    pub fn changed(&self) -> &flume::Receiver<()> {
        &self.changed
    }
}

#[cfg(test)]
mod tests {
    use client_core::stand_in_hub::{Does, StandIn};
    use fetching::serving::serve;
    use protocol::client::voice::VoiceChat;

    use super::*;

    fn on(id: &str, device: &str) -> VoiceChat {
        VoiceChat { id: id.into(), device: device.into(), closed: false }
    }

    fn conversations() -> Conversations {
        let (client, _) = StandIn::default()
            .dialed_as("mac")
            .connect_pipe(client_core::Introduction::on("desktop", "Mac"), |_| Does::Nothing)
            .unwrap();
        Conversations::new(Hub::caught_up_on(&client))
    }

    #[test]
    fn a_hidden_chat_follows_its_device_until_takeover_closure_or_removal() {
        let dir = tempfile::tempdir().unwrap();
        let files = serve(Vec::new()).unwrap();
        let voices = Voices::fetched_from(dir.path().join("phonon"), "this Mac", files.base.clone());
        let mut conversations = conversations();
        let (here, there) = (on("here", "mac"), on("there", "studio"));
        let follow = |chats| Arc::new(ActiveConversations { chats });
        conversations.follow(follow(vec![here.clone(), there.clone()]), &voices);
        assert!(conversations.get(&here.id).is_some_and(Conversation::is_here));
        assert!(conversations.get(&there.id).is_some_and(|c| !c.is_here()));
        assert!(conversations.get(&"typing".into()).is_none());
        assert!(files.requests().is_empty(), "nothing fetched without speech on");

        conversations.follow(follow(vec![on("here", "studio"), on("there", "mac")]), &voices);
        assert!(!conversations.get(&here.id).unwrap().is_here());
        assert!(conversations.get(&there.id).unwrap().is_here());
        let closed = VoiceChat { closed: true, ..on("there", "mac") };
        conversations.follow(follow(vec![closed]), &voices);
        assert!(conversations.get(&here.id).is_none());
        assert!(!conversations.get(&there.id).unwrap().is_here());
    }

    #[test]
    fn a_refused_end_resumes_only_if_the_conversation_is_still_here() {
        let mut conversations = conversations();
        let voices = Voices::silent();
        let here = on("here", "mac");
        conversations.follow(Arc::new(ActiveConversations { chats: vec![here.clone()] }), &voices);
        let ending = conversations.end(&here.id).unwrap();
        assert!(ending.wait().is_err());
        assert!(!conversations.get(&here.id).unwrap().is_here());
        conversations.refused(&here.id, &voices);
        assert!(conversations.get(&here.id).unwrap().is_here());
        conversations.follow(Arc::new(ActiveConversations { chats: vec![on("here", "phone")] }), &voices);
        conversations.refused(&here.id, &voices);
        assert!(!conversations.get(&here.id).unwrap().is_here());
    }
}
