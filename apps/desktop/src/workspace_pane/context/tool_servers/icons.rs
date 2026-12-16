use client_core::tool_servers::{ChatServerId, ChatToolServer};
use client_ui::ToolServerIcon;
use gpui_kit::{App, Div, Window};

use super::plug::Offers;

pub(super) fn mark(server: &ChatToolServer, offers: &Offers, id: &str, window: &mut Window, cx: &mut App) -> Div {
    let icon = match &server.id {
        ChatServerId::BuiltIn(kind) => ToolServerIcon::BuiltIn(*kind),
        ChatServerId::Saved(id) => {
            offers.records.tool_server(id).map_or(ToolServerIcon::Unknown, |saved| ToolServerIcon::Saved(&saved.url))
        }
        ChatServerId::Cli(_) => ToolServerIcon::Unknown,
    };
    icon.draw(id, &server.icons, window, cx)
}
