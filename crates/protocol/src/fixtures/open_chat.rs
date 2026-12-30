use crate::capability::settings::{Effort, Speed};
use crate::client::chat_controls::{
    ChatAccount, ChatActivity, ChatAgent, ChatControlState, ChatStatus, PromptDeliveryState,
};
use crate::client::chats::{ChatMeta, ChatReading};
use crate::model::{AgentKind, AskingToCompact, Interaction, ModelName, Seq};
use crate::prompt::{ComposerSelection, ModelSelection, SelectionOrigin};

pub fn open_chat(id: &str) -> ChatControlState {
    let selection = ModelSelection {
        agent: AgentKind::Claude,
        model: ModelName::named("opus"),
        effort: Effort::Xhigh,
        speed: Speed::Standard,
    };
    ChatControlState {
        id: id.into(),
        rev: crate::model::Rev::new(1),
        workspace_id: "w".into(),
        composer: ComposerSelection { selection: selection.clone(), origin: SelectionOrigin::Unknown },
        agent: ChatAgent {
            selection,
            mode: super::full_access(),
            capabilities: None,
            account: ChatAccount { id: None, source: None, placed_automatically: false, needs_an_account: false },
        },
        interaction: Interaction::Typing,
        activity: ChatActivity {
            status: ChatStatus::Idle,
            stale: false,
            turn: None,
            turn_started_at_ms: None,
            has_tasks: false,
        },
        delivery: PromptDeliveryState {
            has_pending: false,
            waiting: None,
            suspended: None,
            steering: None,
            switch_refused: None,
            compacting: AskingToCompact::NothingToCompact,
        },
    }
}

pub fn chat_meta(id: &str) -> ChatMeta {
    ChatMeta {
        id: id.into(),
        workspace_id: "w".into(),
        title: None,
        closed_at_ms: None,
        reading: ChatReading { reply_seq: Seq::default(), read_seq: Seq::default() },
    }
}
