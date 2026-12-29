//! Reading history never starts a workspace pane. A live pane can reopen a closed chat, create one,
//! follow the worktree or send a draft.
use client_transcript::{Transcript, TranscriptEvent};
use client_ui::{Destination, LinkedProposal};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::Tabs;
use gpui_kit::component::input::Copy;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div,
};
use look::{BarKind, BarSize, ButtonKind, ControlSize, IconSize, IconSizing as _, Space, TabWidth, Type, Typeset as _};
use protocol::find::transcript::TranscriptQuery;
use protocol::model::{Place, Seq, Session, SessionId, WorkspaceId, WorkspaceStatus};

use super::AppView;
use crate::{Find, FindNext, FindPrevious, NextChat, PreviousChat};

pub(super) struct History {
    pub id: WorkspaceId,
    reading: Option<Entity<Transcript>>,
    scroll: gpui_kit::ScrollHandle,
}

#[derive(Clone)]
pub(super) struct Jump {
    pub workspace: WorkspaceId,
    pub chat: SessionId,
    pub seq: Seq,
    pub place: Place,
    pub query: TranscriptQuery,
}

impl AppView {
    pub(crate) fn go_to(&mut self, target: Destination, window: &mut Window, cx: &mut Context<Self>) {
        let (id, chat) = match target {
            Destination::Project(id) => return self.reveal_project(&id, cx),
            Destination::Workspace(id) => (id, None),
            Destination::Chat(id, chat) => (id, Some((chat, None))),
            Destination::Proposal(id, chat, proposal) => (id, Some((chat, Some(proposal)))),
        };
        self.jump = None;
        self.visit_workspace(id, chat, window, cx);
    }

    pub(super) fn visit_result(
        &mut self,
        id: WorkspaceId,
        jump: Option<Jump>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_connected() {
            return;
        }
        // The palette lists what was there as it opened.
        if self.records.workspace(&id).is_none() {
            return self.show_error("This workspace is no longer available.", cx);
        }
        let chat = jump.as_ref().map(|j| (j.chat.clone(), None));
        self.jump = jump;
        self.visit_workspace(id, chat, window, cx);
    }

    fn visit_workspace(
        &mut self,
        id: WorkspaceId,
        chat: Option<(SessionId, Option<LinkedProposal>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(workspace) = self.records.workspace(&id) else { return };
        if matches!(workspace.status, WorkspaceStatus::Archived | WorkspaceStatus::Restoring) {
            if !self.is_connected() {
                return;
            }
            self.selection.choose(id.clone());
            self.show_workspace(cx);
            self.archived = Some(History { id: id.clone(), reading: None, scroll: gpui_kit::ScrollHandle::new() });
            self.say_what_shows();
            self.close_settings(window, cx);
            self.read_on_screen(window.is_window_active(), cx);
            let chat = chat
                .map(|(chat, _)| chat)
                .or_else(|| Session::last_worked_in(self.records.sessions(&id)).map(|s| s.id.clone()));
            window.focus(&self.focus, cx);
            if let Some(chat) = chat {
                self.read_archived(&chat, window, cx);
            }
            cx.notify();
        } else if crate::sidebar::lists(workspace) {
            // Choose the chat first so no other chat is marked read on the way.
            if let Some((chat, proposal)) = chat {
                match self.panes.get(&id).cloned() {
                    Some(pane) => pane.update(cx, |p, cx| p.go_to_chat(chat, proposal, cx)),
                    None => self.chat_to_show = Some((id.clone(), chat, proposal)),
                }
            }
            self.select(id, cx);
            self.close_settings(window, cx);
        }
    }

    /// The pane may first have to wait for the requested chat's reopen record.
    pub(super) fn jump_when_ready(&mut self, cx: &mut Context<Self>) {
        let Some(jump) = &self.jump else { return };
        if Some(&jump.workspace) != self.selected() {
            return;
        }
        let reading = self
            .archived
            .as_ref()
            .and_then(|h| h.reading.clone())
            .or_else(|| self.selected_pane()?.read(cx).transcript());
        if let Some(reading) = reading
            && reading.read(cx).session_id() == &jump.chat
            && let Some(jump) = self.jump.take()
        {
            reading.update(cx, |t, cx| t.go_to_message(jump.seq, jump.place, jump.query, cx));
        }
    }

    fn read_archived(&mut self, id: &SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(feed) = self.feed() else { return };
        let Some(history) = &mut self.archived else { return };
        let Some(session) = self.records.session(id).filter(|s| s.workspace_id == history.id) else { return };
        let view = cx.new(|cx| Transcript::new(self.linked.clone(), &feed, session, cx).read_only());
        cx.subscribe_in(&view, window, |t, _, event, window, cx| {
            if let TranscriptEvent::GoTo(target) = event {
                t.go_to(target.clone(), window, cx);
            }
            if let TranscriptEvent::Error(message) = event {
                t.show_error(message.clone(), cx);
            }
            if matches!(event, TranscriptEvent::ViewChanged) {
                cx.notify();
            }
            if matches!(event, TranscriptEvent::FindClosed) {
                window.focus(&t.focus, cx);
            }
        })
        .detach();
        view.update(cx, |t, cx| t.records_changed(&self.records, cx));
        history.reading = Some(view);
        window.focus(&self.focus, cx);
        self.jump_when_ready(cx);
        cx.notify();
    }

    pub(super) fn refresh_history(&mut self, cx: &mut Context<Self>) {
        let Some(history) = &self.archived else { return };
        let status = self.records.workspace(&history.id).map(|w| w.status);
        if !matches!(status, Some(WorkspaceStatus::Archived | WorkspaceStatus::Restoring)) {
            self.archived = None;
        } else if let Some(view) = &history.reading {
            view.update(cx, |t, cx| t.records_changed(&self.records, cx));
        }
    }

    fn step_history(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(history) = &self.archived else { return };
        let sessions = self.records.sessions(&history.id);
        let Some(reading) = &history.reading else { return };
        let Some(at) = sessions.iter().position(|s| &s.id == reading.read(cx).session_id()) else { return };
        let chat = sessions[super::wrapped_step(at, by, sessions.len())].id.clone();
        self.read_archived(&chat, window, cx);
    }

    pub(super) fn history_view(&self, history: &History, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(w) = self.records.workspace(&history.id) else { return div().into_any_element() };
        let colors = look::colors(cx);
        let project = self.project(&w.project_id).map_or("", |p| p.name.as_str());
        let mut names = vec![project, &w.name];
        if w.branch.as_str() != w.name {
            names.push(w.branch.as_str());
        }
        let title = h_flex()
            .gap(Space::Small)
            .min_w_0()
            .child(div().emphasis().truncate().child(w.label().to_owned()))
            .child(div().truncate().text_color(colors.text_muted).child(names.join("  /  ")));
        let archived = w
            .archived_at_ms
            .and_then(|at| look::date(at, cx))
            .map_or_else(|| "Archived".to_string(), |date| format!("Archived {date}"));
        let when = h_flex()
            .gap(Space::Small)
            .typeset(Type::Detail, window)
            .text_color(colors.text_muted)
            .child(Icon::new(Lucide::Archive).sized(IconSize::Regular, window))
            .child(archived);
        let heading = look::bar(BarKind::Words, BarSize::Regular).child(title).end(when);
        let id = history.id.clone();
        let restoring = w.status == WorkspaceStatus::Restoring;
        let label = if restoring { "Restoring…" } else { "Restore workspace" };
        let button = look::button("restore-workspace", ButtonKind::Main, ControlSize::Regular, label)
            .off(restoring || !self.is_connected() || !self.is_free(cx))
            .on_click(cx.listener(move |t, _, _, cx| t.restore(id.clone(), cx)));
        let mut pane = v_flex().id("archived-workspace").size_full().child(heading);
        if let Some(reading) = &history.reading {
            let active = reading.read(cx).session_id();
            let tabs = self.records.sessions(&history.id).iter().map(|s| {
                let chat = s.id.clone();
                let selected = active == &chat;
                let tab = look::tab(format!("history-{}", s.id), s.label().to_owned(), TabWidth::Even)
                    .showing(selected)
                    .on_click(cx.listener(move |t, _, window, cx| t.read_archived(&chat, window, cx)));
                if selected {
                    reading.read(cx).connection_tab(tab, true, &history.scroll, crate::sides::between(window, cx))
                } else {
                    tab.into_any_element()
                }
            });
            pane = pane
                .child(
                    look::bar(BarKind::Tabs, BarSize::Regular).child(
                        Tabs::new("history-tabs")
                            .flex()
                            .h_full()
                            .min_w_0()
                            .overflow_x_scroll()
                            .track_scroll(&history.scroll)
                            .children(tabs),
                    ),
                )
                .child(div().flex_1().min_h_0().child(Transcript::drawn(reading, cx)));
        } else {
            pane = pane.child(div().flex_1().child(look::nothing_to_show("No chats in this workspace")));
        }
        let more = self.archive_menu(w, cx);
        let actions = h_flex().gap(Space::Small).child(more).child(button);
        pane.child(client_transcript::restore_panel(actions, window, cx)).into_any_element()
    }

    pub(super) fn history_keys(&self, root: gpui_kit::Div, cx: &mut Context<Self>) -> gpui_kit::Div {
        let Some(view) = self.archived.as_ref().and_then(|h| h.reading.clone()) else { return root };
        let read = |view: Entity<Transcript>, forward: bool| {
            move |window: &mut Window, cx: &mut gpui_kit::App| view.update(cx, |t, cx| t.find_next(forward, window, cx))
        };
        let (next, prev, copy) = (read(view.clone(), true), read(view.clone(), false), view.clone());
        let diagnostics = view.clone();
        root.on_action(move |_: &crate::ToggleChatDiagnostics, _, cx| {
            diagnostics.update(cx, Transcript::toggle_diagnostics);
        })
        .on_action(move |_: &Find, window, cx| view.update(cx, |t, cx| t.open_find(window, cx)))
        .on_action(move |_: &FindNext, window, cx| next(window, cx))
        .on_action(move |_: &FindPrevious, window, cx| prev(window, cx))
        .on_action(move |_: &Copy, _, cx| copy.update(cx, |t, cx| t.copy_selection(cx)))
        .on_action(cx.listener(|t, _: &NextChat, window, cx| t.step_history(1, window, cx)))
        .on_action(cx.listener(|t, _: &PreviousChat, window, cx| t.step_history(-1, window, cx)))
    }
}
