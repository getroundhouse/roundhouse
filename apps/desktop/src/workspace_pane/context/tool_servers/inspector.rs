//! The server row and its Back button share a focus stop. Keeping focus in the card also keeps it open while
//! reading, even if the pointer leaves when the card changes height.

use std::collections::HashMap;

use client_core::tool_servers::{ChatServerId, ChatToolServers};
use gpui_kit::assets::IconName;
use gpui_kit::{AnyElement, App, ClickEvent, Context, Entity, FocusHandle, ScrollHandle, Window};
use look::{ButtonKind, ControlSize, Side};
use protocol::model::SessionId;

use super::plug::Offers;
use super::{list, tools};

#[derive(Default)]
pub(super) struct Inspector {
    server: Option<Selection<ChatServerId>>,
    tool: Option<Selection<String>>,
    stops: HashMap<Open, FocusHandle>,
    tabbed: Option<FocusHandle>,
    pub(super) servers: ScrollHandle,
    pub(super) tools: ScrollHandle,
}

struct Selection<T> {
    key: T,
    focus: FocusHandle,
}

#[derive(Clone, Eq, PartialEq, Hash)]
pub(super) enum Open {
    Server(ChatServerId),
    Tool(String),
}

impl Inspector {
    pub(super) fn card(
        id: &SessionId,
        servers: &ChatToolServers,
        offers: &Offers,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        // This state lives only as long as this opening of this chat's card.
        let state = window.use_keyed_state(format!("mcp-inspector-{id}"), cx, |_, _| Self::default());
        let selected = state.update(cx, |shown, _| {
            let selected = shown.server.as_ref().and_then(|picked| {
                let server =
                    servers.server(&picked.key).filter(|s| !s.catalog.is_empty() || s.waiting_for_tools.is_some())?;
                Some((server, picked.focus.clone()))
            });
            let Some((server, focus)) = selected else {
                shown.server = None;
                shown.tool = None;
                return None;
            };
            let tool = shown.tool.as_ref().and_then(|picked| {
                let tool = server.catalog.iter().find(|tool| tool.name == picked.key && tools::has_details(tool))?;
                Some((tool, picked.focus.clone()))
            });
            if tool.is_none() {
                shown.tool = None;
            }
            Some((server, focus, tool))
        });
        match selected {
            None => list::servers(servers, offers, &state, window, cx),
            Some((server, focus, None)) => {
                let back = back("MCP servers", &focus, &state, window);
                tools::list(server, back, focus, offers, &state, window, cx)
            }
            Some((server, _, Some((tool, focus)))) => {
                let back = back(&server.name, &focus, &state, window);
                tools::details(tool, back, window, cx)
            }
        }
    }

    fn back(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let focus =
            self.tool.take().map(|picked| picked.focus).or_else(|| self.server.take().map(|picked| picked.focus));
        if let Some(focus) = focus {
            focus.focus(window, cx);
        }
        cx.notify();
    }
}

fn back(label: &str, focus: &FocusHandle, state: &Entity<Inspector>, window: &Window) -> look::Button {
    look::button("mcp-back", ButtonKind::Quiet, ControlSize::Small, label.to_owned())
        .icon(IconName::ChevronLeft)
        .accessibility_label(format!("Back to {label}"))
        .gives_way()
        .stands_out(&[Side::Left])
        .track_focus(focus)
        .on_click(window.listener_for(state, Inspector::back))
}

impl Open {
    pub(super) fn focus(&self, at: usize, state: &Entity<Inspector>, window: &Window, cx: &mut App) -> FocusHandle {
        state.update(cx, |shown, cx| {
            let focus = shown.stops.entry(self.clone()).or_insert_with(|| cx.focus_handle().tab_stop(true));
            if window.last_input_was_keyboard() && focus.is_focused(window) && shown.tabbed.as_ref() != Some(focus) {
                match self {
                    Self::Tool(_) => shown.tools.scroll_to_item(at),
                    Self::Server(_) => shown.servers.scroll_to_item(at),
                }
                shown.tabbed = Some(focus.clone());
            }
            focus.clone()
        })
    }

    pub(super) fn on(
        self,
        at: usize,
        row: look::ListRow,
        state: &Entity<Inspector>,
        window: &Window,
        cx: &mut App,
    ) -> look::ListRow {
        let focus = self.focus(at, state, window, cx);
        row.track_focus(&focus).on_click(window.listener_for(state, move |shown, _: &ClickEvent, window, cx| {
            focus.focus(window, cx);
            match &self {
                Self::Server(id) => {
                    shown.server = Some(Selection { key: id.clone(), focus: focus.clone() });
                    shown.tools = ScrollHandle::new();
                }
                Self::Tool(name) => shown.tool = Some(Selection { key: name.clone(), focus: focus.clone() }),
            }
            cx.notify();
        }))
    }
}
