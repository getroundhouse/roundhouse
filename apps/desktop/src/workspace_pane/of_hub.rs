use client_core::{Hub, RecordsFeed};
use client_ui::CommandHandle;
use conversation::Conversations;
use gpui_kit::Entity;

use crate::tool_sign_in::ToolSigningIn;

pub(crate) struct OfHub {
    pub(crate) linked: Hub,
    pub(crate) machine: String,
    pub(crate) records: RecordsFeed,
    pub(crate) conversations: Entity<Conversations>,
    pub(crate) tool_sign_in: Entity<ToolSigningIn>,
    /// The app's one change to a workspace at a time, so the pane's Archive waits for any of them.
    pub(crate) workspace_change: CommandHandle,
}
