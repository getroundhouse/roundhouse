use protocol::client::chat_controls::ChatControlState;
use protocol::client::chats::{ChatCreate, ChatsClient, InitialSettings};
use protocol::model::{AgentKind, ChatId, WorkspaceId};

use crate::refusals::edited;
use crate::{ClientError, Hub, new_request_id};

pub fn new_chat_request(workspace_id: WorkspaceId, agent: AgentKind, from: Option<&ChatControlState>) -> ChatCreate {
    ChatCreate {
        id: uuid::Uuid::new_v4().to_string().into(),
        request_id: new_request_id(),
        workspace_id,
        agent,
        settings: new_chat_settings(from, agent),
    }
}

impl Hub {
    pub fn create_chat(&self, request: ChatCreate) -> impl Future<Output = Result<ChatId, ClientError>> + use<> {
        let id = request.id.clone();
        let creating = self.send(|api: ChatsClient| api.create(request));
        async move { edited(creating.await).map(|()| id) }
    }
}

/// Takes the model and effort of `from` when its picker shows the same agent. Not plan mode, which belongs to the task
/// at hand.
fn new_chat_settings(from: Option<&ChatControlState>, agent: AgentKind) -> InitialSettings {
    let Some(choice) = from.map(ChatControlState::composer_selection).filter(|choice| choice.agent == agent) else {
        return InitialSettings::default();
    };
    InitialSettings {
        model: Some(choice.model),
        mode: None,
        effort: choice.effort.known(),
        speed: (!choice.speed.is_standard()).then_some(choice.speed),
    }
}
