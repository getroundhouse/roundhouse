pub(crate) use chat_keys::CHAT_KEY_CONTEXT;
pub use conversing::{CONVERSATION_BAR, CONVERSATION_MODE, CONVERSATION_STOP, CONVERSATION_TYPE, TAKE_OVER};
pub use dictation_ui::{LIVE_LINE, NOTHING_HEARD, SPACE_DICTATES_AFTER, SPACE_LISTENS_AFTER, SPACE_TALKS_AFTER};
pub use event::PaneEvent;
pub use file_tab::Opened;
pub(crate) use keeping::drafted;
pub use microphone::{HIDE, MICROPHONE, TURN_ON};
pub(crate) use of_hub::OfHub;
pub use pushing::{INSTALL_APP, OPEN_GIT};
pub(crate) use reading::OnScreen;
pub use setting_up::{
    CONVERSATION_CARD, CONVERSATION_NOT_NOW, CONVERSATION_RETRY, CONVERSATION_TURN_ON, DICTATION_PROGRESS,
    SPEECH_PROGRESS,
};
pub(crate) use setting_up::{CardIds, SetUpCard};

mod account_wait;
mod agent;
mod attaching;
pub(crate) use attaching::Composed;
mod band;
mod changes_sidebar;
mod chat_keys;
mod chats;
mod closed;
mod composer;
mod starting;
pub(crate) use starting::FirstIssue;
mod context;
mod conversing;
mod dictating;
mod event;
mod file_links;
mod file_tab;
mod finding;
mod focus;
mod front;
mod goals;
mod keeping;
mod microphone;
mod of_hub;
mod proposal_tab;
mod pull_request;
mod pushing;
mod queue;
mod reading;
mod reserving;
mod restarting;
mod setting_up;
mod setup;
mod steps;
mod subagent_tab;
mod tab;
mod tab_keys;
mod talking;
mod terminals;
#[cfg(test)]
mod tests;
mod view;
mod workspace_card;

mod pane;
use pane::{Chat, Next};
pub use pane::{Diff, Showing, WorkspacePane};
