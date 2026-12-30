//! A terminal's view is made the first time it shows and kept while it's open, so it keeps its place. A shell that
//! ends, however it does, takes its tab with it, since the hub drops the terminal's record.

use std::collections::HashMap;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::Icon;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, Focusable as _, IntoElement as _, ParentElement as _,
    Styled, Window, div,
};
use look::{IconSizing as _, InRegion as _, Region};
use protocol::client::terminals::{TerminalClose, TerminalOpen};
use protocol::model::{Terminal, TerminalId};
use protocol::terminal::TerminalSize;
use terminal_view::{Room, TerminalView};

use super::{Next, PaneEvent, Showing, WorkspacePane, tab};
use crate::sides;

/// Its view changes it to the size it has room for as soon as it's drawn.
const OPENING_SIZE: TerminalSize = TerminalSize { cols: 80, rows: 24 };

/// Changes on every frame of a sidebar's slide beside it.
fn room(cx: &App) -> Room {
    if sides::sliding(cx) { Room::Moving } else { Room::Settled }
}

#[derive(Default)]
pub(super) struct Terminals {
    in_front: Option<TerminalId>,
    views: HashMap<TerminalId, Entity<TerminalView>>,
    /// Whether a terminal is being opened, so another press doesn't open a second.
    opening: bool,
    following: Option<client_core::FollowedTerminals>,
}

impl Terminals {
    pub(super) fn set_in_front(&mut self, in_front: Option<TerminalId>) {
        self.in_front = in_front;
    }
}

impl WorkspacePane {
    pub(crate) fn follows_terminals(&self) -> bool {
        self.terminals.following.is_some()
    }

    fn open_terminals(&self) -> &[Terminal] {
        self.shown.terminals()
    }

    pub(super) fn terminal_in_front(&self) -> Option<&TerminalId> {
        let id = self.terminals.in_front.as_ref()?;
        self.terminals.views.contains_key(id).then_some(id)
    }

    pub(super) fn view_in_front(&self) -> Option<&Entity<TerminalView>> {
        self.terminal_in_front().and_then(|id| self.terminals.views.get(id))
    }

    /// Shows it once client-core's copy of the records has it.
    pub fn new_terminal(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.terminals.opening, true) {
            return;
        }
        let (workspace_id, id) = (self.workspace().id.clone(), client_core::new_terminal_id());
        let opening = self.linked.ask(TerminalOpen { workspace_id, id, size: OPENING_SIZE });
        cx.spawn(async move |this, cx| {
            let opened = opening.recv().await;
            let _ = this.update(cx, |t, cx| {
                t.terminals.opening = false;
                match opened {
                    Ok(terminal) => t.show_terminal(terminal.id, cx),
                    Err(e) => {
                        cx.emit(PaneEvent::Error(client_core::refusals::couldnt("open a terminal", &e)));
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn show_terminal(&mut self, id: TerminalId, cx: &mut Context<Self>) {
        if !self.open_terminals().iter().any(|open| open.id == id) {
            self.showing_next = Some(Next::Terminal(id));
            return;
        }
        if self.terminals.views.contains_key(&id) {
            self.bring_terminal_to_front(id, cx);
            return;
        }
        self.with_window(cx, move |t, window, cx| {
            // Closed before this ran.
            if !t.open_terminals().iter().any(|open| open.id == id) {
                return;
            }
            // Asked for again before this ran, which made its view, but it comes to the front, since another may
            // have been asked for between.
            if !t.terminals.views.contains_key(&id) {
                let open = t.linked.open_terminal(&id);
                let view = cx.new(|cx| TerminalView::new(open, room, window, cx));
                t.terminals.views.insert(id.clone(), view);
                t.follow_terminals();
            }
            t.bring_terminal_to_front(id, cx);
        });
    }

    /// A shell ending while the pane is hidden still has to release its view.
    fn follow_terminals(&mut self) {
        let needed = self.drawn() || !self.terminals.views.is_empty();
        if needed && self.terminals.following.is_none() {
            self.terminals.following = Some(self.records.follow_terminals(&self.workspace().id));
        } else if !needed {
            self.terminals.following = None;
        }
    }

    pub(super) fn terminals_shown(&mut self, cx: &mut Context<Self>) {
        self.follow_terminals();
        let shown = self.terminal_in_front().filter(|_| self.drawn() && self.showing() == Showing::Terminal);
        for (id, view) in &self.terminals.views {
            view.read(cx).open_terminal().set_shown(shown == Some(id));
        }
    }

    fn bring_terminal_to_front(&mut self, id: TerminalId, cx: &mut Context<Self>) {
        self.terminals.in_front = Some(id);
        self.bring_to_front(Showing::Terminal, cx);
    }

    pub(super) fn close_terminal(&mut self, id: TerminalId, cx: &mut Context<Self>) {
        let was_in_front = self.terminal_in_front() == Some(&id);
        let closing = match self.terminals.views.get(&id) {
            Some(view) => view.read(cx).open_terminal().close_shell(&self.linked),
            None => self.linked.ask(TerminalClose { id }),
        };
        cx.spawn(async move |this, cx| match closing.recv().await {
            Ok(_) => {}
            // Its shell ended on its own as it was closed, so it's gone either way.
            Err(e) if e.is_not_found() => {}
            Err(e) => {
                let _ = this.update(cx, |_, cx| {
                    cx.emit(PaneEvent::Error(client_core::refusals::couldnt("close the terminal", &e)));
                });
            }
        })
        .detach();
        if was_in_front {
            self.show_chat(cx);
        }
    }

    pub(super) fn set_terminals(&mut self, cx: &mut Context<Self>) {
        let open: Vec<TerminalId> = self.open_terminals().iter().map(|terminal| terminal.id.clone()).collect();
        self.terminals.views.retain(|id, _| open.contains(id));
        if self.terminals.in_front.is_some() && self.terminal_in_front().is_none() {
            self.show_chat(cx);
        }
        self.follow_terminals();
    }

    pub(super) fn focus_terminal(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.view_in_front() {
            window.focus(&view.focus_handle(cx), cx);
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn terminal(&self) -> Option<Entity<TerminalView>> {
        self.view_in_front().cloned()
    }

    pub(super) fn terminal_view(&self) -> Option<AnyElement> {
        let inset =
            div().size_full().pl(look::Space::Medium).pt(look::Space::Small).child(self.view_in_front()?.clone());
        Some(div().region(Region::Terminal).flex_1().min_h_0().w_full().child(inset).into_any_element())
    }

    /// After the first tab, each is numbered by its place among them.
    pub(super) fn terminal_tabs(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ids: Vec<TerminalId> = self.open_terminals().iter().map(|terminal| terminal.id.clone()).collect();
        (1..).zip(ids).map(|(number, id)| self.terminal_tab(&id, number, window, cx)).collect()
    }

    fn terminal_tab(&self, id: &TerminalId, number: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let name = if number == 1 { "Terminal".to_owned() } else { format!("Terminal {number}") };
        let selected = self.showing() == Showing::Terminal && self.terminal_in_front() == Some(id);
        let (to_show, to_close) = (id.clone(), id.clone());
        let close_id = ElementId::Name(format!("close-terminal-{id}").into());
        let close = tab::close_button(close_id, "Close terminal", cx, move |t, _, cx| {
            t.close_terminal(to_close.clone(), cx);
        });
        look::tab(format!("terminal-{id}"), name, look::TabWidth::Even)
            .mark(Icon::new(Lucide::Terminal).sized(look::IconSize::Large, window))
            .showing(selected)
            .closes(close)
            .on_click(cx.listener(move |t, _, _, cx| t.show_terminal(to_show.clone(), cx)))
            .into_any_element()
    }
}
