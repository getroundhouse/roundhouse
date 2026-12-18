use std::cmp::Reverse;

use client_core::records::Snapshot;
use client_core::workspace_order::search;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::{
    AnyElement, AppContext as _, Context, ElementId, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
};
use look::{ButtonKind, FieldKind, IconSize, IconSizing as _, RowSize, Space, Type, Typeset as _};
use protocol::model::Workspace;

use super::workspaces::heading;
use super::{Followed, MobileApp, Panel};
use crate::chrome;
use crate::hub_link::listed;

pub(super) const RECENT: usize = 3;

pub(super) struct Search {
    input: Entity<InputState>,
    _changes: Subscription,
}

impl Search {
    pub(super) fn new(window: &mut Window, cx: &mut Context<MobileApp>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let changes = cx.subscribe(&input, |app, _, event, cx| {
            if matches!(event, InputEvent::Focus) {
                app.open.searching = true;
                app.open.pan = None;
            }
            cx.notify();
        });
        Self { input, _changes: changes }
    }
}

impl MobileApp {
    pub(super) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open.searching = true;
        self.open.pan = None;
        self.search.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub(super) fn cancel_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.searching {
            self.open.searching = false;
            window.blur(cx);
            self.search.input.update(cx, |input, cx| input.set_value("", window, cx));
            cx.notify();
        }
    }

    pub(super) fn search_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let field = look::field("workspace-search", &self.search.input, FieldKind::Boxed, chrome::TAPPED)
            .icon(IconName::Search)
            .accessibility_label("Search workspaces")
            .grows();
        let field = h_flex()
            .flex_1()
            .min_w_0()
            .child(field)
            .on_mouse_down(MouseButton::Left, cx.listener(|app, _, window, cx| app.focus_search(window, cx)));
        let cancel = self.open.searching.then(|| {
            look::button("cancel-search", ButtonKind::Borderless, chrome::TAPPED, "Cancel")
                .on_click(cx.listener(|app, _, window, cx| app.cancel_search(window, cx)))
        });
        h_flex().flex_none().w_full().px(Space::Large).pt(Space::Medium).gap(Space::Small).child(field).children(cancel)
    }

    pub(super) fn results(
        &self,
        records: &Snapshot,
        followed: &Followed,
        ready: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let query = self.search.input.read(cx).value().trim().to_lowercase();
        let selected = self.selected(cx);
        let mut found: Vec<_> = records.workspaces().iter().filter(|w| listed(w)).collect();
        if query.is_empty() {
            found.retain(|w| Some(&w.id) != selected);
            found.sort_by_key(|w| {
                (
                    followed.recent.iter().position(|id| id == &w.id).unwrap_or(usize::MAX),
                    Reverse(w.last_active_at_ms()),
                )
            });
            found.truncate(RECENT);
        } else {
            let mut ranked: Vec<_> = found
                .into_iter()
                .filter_map(|w| {
                    let key = search::rank(w, search::number(records, w).as_deref(), &query)?;
                    Some((key, w))
                })
                .collect();
            ranked.sort_by_key(|(key, _)| *key);
            found = ranked.into_iter().map(|(_, w)| w).collect();
        }
        let muted = look::colors(cx).text_muted;
        let mut list =
            div().id("workspace-results").flex_1().min_h_0().w_full().overflow_y_scroll().px(look::ROWS_INSET);
        if !found.is_empty() {
            let title = if query.is_empty() { "Recent" } else { "Workspaces" };
            list = list.child(heading(title, muted, window));
            for w in found {
                list = list.child(Self::result(w, records, ready, window, cx));
            }
        } else if !query.is_empty() {
            list = list.child(look::nothing_to_show("No matching workspaces"));
        }
        if query.is_empty() {
            list = list.child(heading("Quick actions", muted, window));
            for (id, title, icon, panel) in [
                ("quick-new", "New workspace", IconName::Plus, Panel::NewWorkspace),
                ("quick-settings", "Settings", IconName::Settings, Panel::Settings),
            ] {
                let action = look::list_row(id, RowSize::Regular)
                    .button(title)
                    .off(!ready && panel == Panel::NewWorkspace)
                    .child(Icon::new(icon).sized(IconSize::Large, window).text_color(muted))
                    .child(title)
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.cancel_search(window, cx);
                        app.show_panel(Some(panel), cx);
                    }));
                list = list.child(action);
            }
        }
        list.child(div().h(crate::safe_area::insets(window, cx).effective().bottom)).into_any_element()
    }

    fn result(w: &Workspace, records: &Snapshot, ready: bool, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let project = records.project(&w.project_id).map_or_else(String::new, |p| p.name.clone());
        let signal = client_ui::workspace_signal(w, records.sessions(&w.id));
        let work = client_ui::recorded_work(&records.workspace_pull_request(&w.id));
        let id = w.id.clone();
        let title = w.label().to_string();
        let names = v_flex().flex_1().min_w_0().child(div().truncate().child(title.clone())).child(
            div()
                .truncate()
                .typeset(Type::Detail, window)
                .text_color(look::colors(cx).text_muted)
                .child(project.clone()),
        );
        look::list_row(ElementId::Name(format!("result-{id}").into()), RowSize::Large)
            .button(format!("{title}, {project}"))
            .off(!ready)
            .opens()
            .child(look::mark(signal, work, look::Size::Row, cx))
            .child(names)
            .on_click(cx.listener(move |app, _, window, cx| app.choose_workspace(&id, window, cx)))
    }
}
