use client_core::{Hub, RecordsFeed};
use conversation::Conversations;
use gpui_kit::Entity;

use crate::tool_sign_in::ToolSigningIn;

/// Every pane of the hub's view shares it.
pub(crate) struct OfHub {
    pub(crate) linked: Hub,
    pub(crate) machine: String,
    pub(crate) records: RecordsFeed,
    pub(crate) conversations: Entity<Conversations>,
    pub(crate) tool_sign_in: Entity<ToolSigningIn>,
}
