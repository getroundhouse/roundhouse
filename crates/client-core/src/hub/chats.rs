use std::sync::Arc;

use protocol::client::chat_controls::{ChatControlState, ChatControlsClient};
use protocol::client::chat_lists::{ChatList, ChatNeeds};
use protocol::client::chats::{ChatMeta, ChatsClient};
use protocol::client::voice::{ActiveConversations, VoiceClient};
use protocol::model::{ChatId, WorkspaceId};

use super::Hub;
use crate::ListWatch;

impl Hub {
    pub fn active_conversations(&self) -> ListWatch<ActiveConversations> {
        ListWatch::new(self.client::<VoiceClient>().active())
    }

    pub fn chat_needs(&self) -> ListWatch<ChatNeeds> {
        ListWatch::new(self.client::<ChatsClient>().notification_candidates())
    }

    pub fn chat_list(&self, workspace: &WorkspaceId) -> ListWatch<ChatList> {
        ListWatch::new(self.client::<ChatsClient>().list(workspace.clone()))
    }

    pub fn chat_meta(&self, id: &ChatId) -> ListWatch<ChatMeta> {
        ListWatch::new(self.client::<ChatsClient>().meta(id.clone()))
    }

    /// A link can open the chat as soon as the hub authenticates, independently of either list or the transcript.
    pub fn open_chat(&self, id: &ChatId) -> ListWatch<ChatControlState> {
        ListWatch::new(self.client::<ChatControlsClient>().state(id.clone()))
    }
}

/// The two reads a selected editor holds. Each can be refreshed independently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedChat {
    pub meta: Arc<ChatMeta>,
    pub controls: Arc<ChatControlState>,
}

impl SelectedChat {
    pub fn is_open(&self) -> bool {
        self.meta.is_open()
    }

    pub fn unread(&self) -> bool {
        self.meta.unread()
    }

    pub fn label(&self) -> &str {
        self.meta.label()
    }
}

impl std::ops::Deref for SelectedChat {
    type Target = ChatControlState;

    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}
