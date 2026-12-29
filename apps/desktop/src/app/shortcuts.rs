//! macOS greys out an item when nothing where focus is takes its action, so each shortcut is taken only where it can
//! act.

use client_core::marking::Mark;
use gpui_kit::component::input::Copy;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Context, Div, InteractiveElement, Window};

use super::selection::Way;
use super::{AppView, corner};
use crate::sides::{Side, Sidebar};
use crate::workspace_pane::{Showing, WorkspacePane};
use crate::{
    AddRepository, ArchiveWorkspace, CloseChat, ConversationMode, CreatePullRequest, Find, FindNext, FindPrevious,
    GoBack, GoForward, MarkWorkspace, NewChat, NewTerminal, NewWorkspace, NextChat, NextWorkspace, PreviousChat,
    PreviousWorkspace, StopAgent, ToggleDiff, ToggleSidebar, menus,
};

impl AppView {
    pub(super) fn with_shortcuts(&self, root: Div, cx: &mut Context<Self>) -> Div {
        let connected = self.is_connected();
        // Settings, which stands in for the sidebar, leaves these out, so there's always one to hide.
        root.on_action(cx.listener(|_, _: &ToggleSidebar, _, cx| corner::toggle_sidebar(cx)))
            .when(connected && self.current_project().is_some(), |root| {
                root.on_action(cx.listener(|t, _: &NewWorkspace, window, cx| t.new_workspace_here(window, cx)))
            })
            .when(connected, |root| {
                root.on_action(cx.listener(|t, _: &crate::OpenPalette, window, cx| t.open_palette(false, window, cx)))
                    .on_action(
                        cx.listener(|t, _: &crate::SearchTranscripts, window, cx| t.open_palette(true, window, cx)),
                    )
            })
            .when(connected, |root| {
                root.on_action(cx.listener(|t, _: &AddRepository, window, cx| t.add_repository(window, cx)))
            })
            .when(self.can_go_through_history(Way::Back), |root| {
                root.on_action(cx.listener(|t, _: &GoBack, _, cx| t.go_through_history(Way::Back, cx)))
            })
            .when(self.can_go_through_history(Way::Forward), |root| {
                root.on_action(cx.listener(|t, _: &GoForward, _, cx| t.go_through_history(Way::Forward, cx)))
            })
            .when(!self.visible_workspaces().is_empty(), |root| {
                root.on_action(cx.listener(|t, _: &NextWorkspace, _, cx| t.step_selection(1, cx)))
                    .on_action(cx.listener(|t, _: &PreviousWorkspace, _, cx| t.step_selection(-1, cx)))
            })
            // Home hides the selected workspace, so nothing acts on it unseen.
            .when(self.selected_pane().is_some() && self.workspace_showing(), |root| with_workspace_shortcuts(root, cx))
            .when(self.marking_showing(cx).is_some(), |root| {
                root.on_action(cx.listener(|t, _: &MarkWorkspace, _, cx| {
                    if let Some((mark, chats)) = t.selected().and_then(|id| t.workspace_marking(id, cx)) {
                        t.mark_chats(mark, chats, cx);
                    }
                }))
            })
            .when(self.chat_showing(cx), |root| with_chat_shortcuts(root, cx))
            .when(self.find_showing(cx), |root| with_find_shortcuts(root, cx))
            .when(self.archived.is_some() && self.workspace_showing(), |root| self.history_keys(root, cx))
    }

    /// `None` while there's no reply in it to mark, or Home hides it.
    fn marking_showing(&self, cx: &Context<Self>) -> Option<Mark> {
        let id = self.selected().filter(|_| self.selected_pane().is_some() && self.workspace_showing())?;
        self.workspace_marking(id, cx).map(|(mark, _)| mark)
    }

    fn find_showing(&self, cx: &Context<Self>) -> bool {
        let pane = self.selected_pane().filter(|_| self.workspace_showing()).map(|pane| pane.read(cx));
        pane.is_some_and(|pane| pane.can_find(cx))
    }

    fn chat_showing(&self, cx: &Context<Self>) -> bool {
        let pane = self.selected_pane().filter(|_| self.workspace_showing()).map(|pane| pane.read(cx));
        pane.is_some_and(|pane| pane.showing() == Showing::Chat && pane.transcript().is_some())
    }

    /// macOS only shows what it was last given. Cheap when nothing has changed, so every frame can ask, which catches
    /// every way it can change.
    pub(super) fn keep_menus_current(&mut self, window: &Window, cx: &mut Context<Self>) {
        let pane = self.selected_pane().map(|pane| pane.read(cx));
        let says = menus::Says {
            performance_stats: window.frame_history().is_some(),
            sidebar_open: Side::Left.state(cx) == Sidebar::Open,
            diff_open: pane.is_some_and(|pane| pane.changes_open(cx)),
            showing: pane.map_or(Showing::Chat, WorkspacePane::showing),
            marking: self.marking_showing(cx),
        };
        if Some(says) != self.menus_say {
            self.menus_say = Some(says);
            // Not while the window draws.
            let view = cx.weak_entity();
            cx.defer(move |cx| {
                if view.upgrade().is_some_and(|view| view.read(cx).visible) {
                    menus::show(says, cx);
                }
            });
        }
    }

    fn update_selected_pane(
        &self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut WorkspacePane, &mut Context<WorkspacePane>),
    ) {
        if let Some(pane) = self.selected_pane() {
            pane.update(cx, update);
        }
    }
}

/// A terminal, a file tab or a subagent tab in front hides the chat, so nothing takes these then, rather than act on a
/// chat out of sight.
fn with_chat_shortcuts(root: Div, cx: &mut Context<AppView>) -> Div {
    root.on_action(cx.listener(|t, _: &StopAgent, _, cx| t.update_selected_pane(cx, WorkspacePane::stop_from_keyboard)))
        .on_action(cx.listener(|t, _: &crate::ToggleChatDiagnostics, _, cx| {
            if let Some(view) = t.selected_pane().and_then(|pane| pane.read(cx).transcript()) {
                view.update(cx, client_transcript::Transcript::toggle_diagnostics);
            }
        }))
        .on_action(cx.listener(|t, _: &ConversationMode, window, cx| {
            t.update_selected_pane(cx, |pane, cx| pane.start_conversation(window, cx));
        }))
}

/// Find is there while what shows can be looked in, as `WorkspacePane::can_find` says.
fn with_find_shortcuts(root: Div, cx: &mut Context<AppView>) -> Div {
    root.on_action(cx.listener(|t, _: &Find, window, cx| t.update_selected_pane(cx, |p, cx| p.find(window, cx))))
        .on_action(cx.listener(|t, _: &FindNext, window, cx| {
            t.update_selected_pane(cx, |pane, cx| pane.find_next(true, window, cx));
        }))
        .on_action(cx.listener(|t, _: &FindPrevious, window, cx| {
            t.update_selected_pane(cx, |pane, cx| pane.find_next(false, window, cx));
        }))
}

fn with_workspace_shortcuts(root: Div, cx: &mut Context<AppView>) -> Div {
    root.on_action(cx.listener(|t, _: &ToggleDiff, _, cx| t.update_selected_pane(cx, WorkspacePane::toggle_changes)))
        .on_action(cx.listener(|t, _: &CreatePullRequest, _, cx| {
            t.update_selected_pane(cx, WorkspacePane::create_pull_request);
        }))
        .on_action(cx.listener(|t, _: &NewChat, _, cx| t.update_selected_pane(cx, WorkspacePane::new_chat)))
        .on_action(cx.listener(|t, _: &NewTerminal, _, cx| t.update_selected_pane(cx, WorkspacePane::new_terminal)))
        .on_action(cx.listener(|t, _: &CloseChat, window, cx| {
            t.update_selected_pane(cx, |pane, cx| pane.close_tab(window, cx));
        }))
        .on_action(cx.listener(|t, _: &NextChat, _, cx| t.update_selected_pane(cx, |pane, cx| pane.step_chat(1, cx))))
        .on_action(
            cx.listener(|t, _: &PreviousChat, _, cx| t.update_selected_pane(cx, |pane, cx| pane.step_chat(-1, cx))),
        )
        .on_action(cx.listener(|t, _: &ArchiveWorkspace, _, cx| {
            if let Some(id) = t.selected().cloned() {
                t.archive(id, false, cx);
            }
        }))
        .on_action(cx.listener(|t, _: &Copy, window, cx| {
            t.update_selected_pane(cx, |pane, cx| pane.copy_showing(window, cx));
        }))
}
