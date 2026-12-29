use client_core::records::Snapshot;
use gpui_kit::{App, Context};
use protocol::model::WorkspaceId;

use super::selection::Way;
use super::{AppView, wrapped_step};
use crate::preferences;

impl AppView {
    pub fn selected(&self) -> Option<&WorkspaceId> {
        self.selection.workspace()
    }

    pub fn select(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        self.selection.choose(id);
        self.show_selection(cx);
    }

    /// The one the window was on, if the sidebar lists it, or else the first of its project, or else the top of the
    /// sidebar. A collapsed project stays collapsed, since nobody asked for its workspace now.
    pub(super) fn select_a_fall_back(&mut self, cx: &App) {
        let left_on = || preferences::last_workspace(self.hub.hub_key(), cx);
        let last = self.selected().cloned().or_else(left_on);
        let project = last.as_ref().and_then(|id| self.records.workspace(id)).map(|workspace| &workspace.project_id);
        let instead = last
            .clone()
            .filter(listed_in(&self.records))
            .or_else(|| crate::sidebar::first_in(self, project?, cx))
            .or_else(|| crate::sidebar::shown(self, cx).into_iter().next())
            .or_else(|| crate::sidebar::listed(self, cx).into_iter().next());
        self.selection.fall_back(instead);
    }

    pub(super) fn keep_selected(&self, cx: &mut App) {
        if let Some(id) = self.selected() {
            preferences::left_on(self.hub.hub_key(), id, cx);
        }
    }

    pub(super) fn go_through_history(&mut self, way: Way, cx: &mut Context<Self>) {
        if way == Way::Back && self.draft_showing() {
            self.dismiss_start(cx);
            return;
        }
        if self.back_to_what_home_covers(way) || self.selection.go(way, listed_in(&self.records)) {
            self.show_selection(cx);
        }
    }

    pub(super) fn can_go_through_history(&self, way: Way) -> bool {
        (way == Way::Back && self.draft_showing())
            || self.back_to_what_home_covers(way)
            || self.selection.can_go(way, listed_in(&self.records))
    }

    fn back_to_what_home_covers(&self, way: Way) -> bool {
        way == Way::Back && !self.workspace_showing() && self.selected().is_some()
    }

    fn show_selection(&mut self, cx: &mut Context<Self>) {
        crate::sides::dismiss(cx);
        if self.archived.as_ref().is_some_and(|history| Some(&history.id) == self.selected()) {
            self.show_workspace(cx);
            self.read_on_screen_now(cx);
            cx.notify();
            return;
        }
        self.archived = None;
        if self.jump.as_ref().is_some_and(|jump| Some(&jump.workspace) != self.selected()) {
            self.jump = None;
        }
        if let Some(id) = self.selected().cloned() {
            self.show_in_sidebar(&id, cx);
        }
        self.keep_selected(cx);
        self.show_workspace(cx);
        self.show_selected(cx);
        self.say_what_shows();
        cx.notify();
    }

    /// Selects the workspace `by` rows away among those showing, wrapping around. From a workspace in a collapsed
    /// project, that's from the nearest one showing on that side of where its row would be.
    pub(super) fn step_selection(&mut self, by: isize, cx: &mut Context<Self>) {
        let visible = crate::sidebar::shown(self, cx);
        if visible.is_empty() {
            return;
        }
        let at = self.selected().and_then(|id| visible.iter().position(|v| v == id));
        let at = at.or_else(|| self.beside_the_selected(&visible, by, cx)).unwrap_or(if by > 0 {
            visible.len() - 1
        } else {
            0
        });
        let next = wrapped_step(at, by, visible.len());
        self.select(visible[next].clone(), cx);
    }

    /// The one just above where its row would be for a step down, and the one just below for a step up, so the step
    /// lands on the other.
    fn beside_the_selected(&self, visible: &[WorkspaceId], by: isize, cx: &App) -> Option<usize> {
        let selected = self.selected()?;
        let listed = crate::sidebar::listed(self, cx);
        let place = listed.iter().position(|id| id == selected)?;
        let above = listed[..place].iter().filter(|id| visible.contains(id)).count();
        Some(if by > 0 { wrapped_step(above, -1, visible.len()) } else { above % visible.len() })
    }
}

fn listed_in(records: &Snapshot) -> impl Fn(&WorkspaceId) -> bool + '_ {
    |id| records.workspace(id).is_some_and(crate::sidebar::lists)
}
