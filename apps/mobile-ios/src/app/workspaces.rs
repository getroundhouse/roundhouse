use client_core::records::Snapshot;
use client_core::workspace_order::Sort;
use client_ui::HubUpdate;
use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{RowSize, Space, Type, Typeset as _};
use protocol::client::chat_lists::WorkspaceRow;
use protocol::model::{ChatId, WorkspaceId};

use super::drawer::Place;
use super::{Followed, MobileApp, Panel};
use crate::chat::ChatView;
use crate::chrome;
use crate::hub_link::listed;

const ROW: RowSize = RowSize::Regular;

impl MobileApp {
    pub(super) fn workspaces_screen(&self, followed: &Followed, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let link = followed.link.read(cx);
        let name = link.paired().hub_name.clone();
        let update = link.state().update();
        let snapshot = link.snapshot();
        let failure = snapshot.as_ref().and_then(Snapshot::directory_error).filter(|_| update.is_none());
        let records = snapshot.filter(Snapshot::workspaces_loaded);
        let ready = link.is_ready();
        let settings = chrome::icon_button("settings", IconName::Settings, "Settings")
            .on_click(cx.listener(|app, _, _, cx| app.show_panel(Some(Panel::Settings), cx)));
        let hub = chrome::icon_button("hub", IconName::Server, "Hub")
            .on_click(cx.listener(|app, _, _, cx| app.show_panel(Some(Panel::Hub), cx)));
        let new = chrome::icon_button("new-workspace", IconName::Plus, "New workspace")
            .off(!ready || (failure.is_some() && records.is_none()))
            .on_click(cx.listener(|app, _, _, cx| app.show_panel(Some(Panel::NewWorkspace), cx)));
        let back = self.drawer_header().then(|| {
            chrome::back(cx, |app: &mut Self, window, cx| app.settle(Place::Home, window, cx))
                .named("drawer-back", "Back to Home")
        });
        let header = chrome::header(
            name.clone().into(),
            Some(chrome::connection(link.state())),
            back.as_ref(),
            if back.is_some() { vec![settings, new] } else { vec![settings, hub, new] },
            window,
            cx,
        )
        .menu("hubs", self.hubs_menu(cx));
        let retry = || {
            look::button("retry-workspaces", look::ButtonKind::Main, chrome::TAPPED, "Try again")
                .on_click(cx.listener(|app, _, _, cx| app.connect_again(cx)))
        };
        if let (None, Some(error)) = (&records, failure) {
            let failed = look::empty(look::EmptyKind::Failed, "Can’t load workspaces")
                .says(client_core::refusals::couldnt_call("load workspaces", error))
                .answer(retry());
            return v_flex().size_full().child(header).child(div().flex_1().child(failed)).into_any_element();
        }
        let warning = failure.map(|error| chrome::workspace_error("refresh workspaces", error).answer(retry()));
        let search = records.as_ref().map(|_| self.search_bar(cx).into_any_element());
        let none =
            !records.as_ref().is_some_and(|records| records.workspaces().iter().any(|workspace| listed(workspace)));
        let body = match records {
            _ if none && let Some(update) = update => updating(update),
            Some(records) if self.open.searching => self.results(&records, followed, ready, window, cx),
            None if ready => chrome::empty("Loading workspaces", ""),
            None => chrome::empty(format!("Connecting to {name}"), "The workspaces show once it's connected."),
            Some(_) if none && self.open.project.is_none() => chrome::empty("No workspaces", "Tap + to start one."),
            Some(records) => {
                self.list(&records, ready, crate::safe_area::insets(window, cx).safe_area.bottom, window, cx)
            }
        };
        let error = self.error.clone().map(chrome::error);
        v_flex()
            .size_full()
            .child(header)
            .children(search)
            .children(error)
            .children(warning)
            .child(body)
            .into_any_element()
    }

    fn list(
        &self,
        records: &Snapshot,
        ready: bool,
        bottom: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = look::colors(cx).text_muted;
        let mut sections = Vec::new();
        let workspaces = records.workspaces();
        let mut by_project = std::collections::HashMap::new();
        for (at, workspace) in workspaces.iter().enumerate().filter(|(_, w)| listed(w)) {
            by_project.entry(&workspace.project_id).or_insert_with(Vec::new).push(at);
        }
        for project in records.projects() {
            let mut shown = by_project.remove(&project.id).unwrap_or_default();
            let target = self.open.project.as_ref().filter(|target| target.id == project.id);
            if let Some(target) = target {
                target.reveal(&self.open.scroll, sections.len());
            } else if shown.is_empty() {
                continue;
            }
            Sort::default().sort(&mut shown, workspaces);
            let mut section = v_flex().w_full().px(look::ROWS_INSET).child(
                heading(&project.name, muted, window)
                    .id(ElementId::Name(format!("project-{}", project.id).into()))
                    .test_support(),
            );
            for workspace in shown.into_iter().map(|w| &workspaces[w]) {
                section = section.child(self.row(workspace, ready, window, cx));
            }
            sections.push(section);
        }
        div()
            .id("workspaces")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.open.scroll)
            .children(sections)
            .child(div().h(bottom))
            .test_support()
            .into_any_element()
    }

    fn row(&self, workspace: &WorkspaceRow, ready: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = look::colors(cx);
        let work = client_ui::recorded_work(workspace);
        let signal = client_ui::workspace_signal(workspace);
        let needs_a_look = client_core::marking::Alerts::workspace(workspace).needs_a_look();
        let id = workspace.id.clone();
        let selected = self.selected(cx) == Some(&id);
        let name = div()
            .flex_1()
            .min_w_0()
            .typeset(Type::Body, window)
            .truncate()
            .text_color(if needs_a_look || selected { colors.text } else { colors.text_muted })
            .when(needs_a_look, look::Typeset::emphasis)
            .child(workspace.label().to_string());
        look::list_row(ElementId::Name(format!("workspace-{}", workspace.id).into()), ROW)
            .chosen(selected)
            .off(!ready)
            .child(look::mark(signal, work, look::Size::Row, cx))
            .child(name)
            .opens()
            .on_click(cx.listener(move |app, _, window, cx| app.choose_workspace(&id, window, cx)))
            .when(ready, |row| row.right_click_menu(self.workspace_menu(workspace, cx)))
            .into_any_element()
    }

    pub(super) fn selected<'a>(&self, cx: &'a gpui_kit::App) -> Option<&'a WorkspaceId> {
        self.open.chat.as_ref().map(|open| open.chat.read(cx).workspace())
    }

    pub(super) fn choose_workspace(&mut self, id: &WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected(cx) == Some(id) {
            self.cancel_search(window, cx);
            self.settle(Place::Chat, window, cx);
        } else {
            self.open_workspace(id, None, window, cx);
        }
    }

    /// Needs a connection, since the chat reads its history from the hub.
    pub(super) fn open_workspace(
        &mut self,
        id: &WorkspaceId,
        requested: Option<(&ChatId, Option<&client_ui::LinkedProposal>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = self.link() else { return };
        let Some(hub) = link.read(cx).ready() else { return };
        let records = hub.feed.snapshot();
        let Some(workspace) = records.workspace(id).cloned() else { return };
        let chat = requested.map(|(id, _)| id.clone());
        let chat = cx.new(|cx| ChatView::new(workspace, chat, hub, window, cx));
        if let Some((id, Some(proposal))) = requested {
            chat.update(cx, |chat, cx| chat.open_linked_proposal(id.clone(), proposal.clone(), cx));
        }
        self.open_chat(chat, window, cx);
    }
}

fn updating(update: HubUpdate) -> AnyElement {
    client_ui::waiting_for_hub("Updating hub")
        .updated(update.percent)
        .says(Some("The workspaces show once it’s done."))
        .into_any_element()
}

pub(super) fn heading(name: &str, muted: gpui_kit::Hsla, window: &Window) -> gpui_kit::Div {
    div()
        .h(RowSize::Small.height(window))
        .flex()
        .items_end()
        .px(Space::Medium)
        .pb(Space::XSmall)
        .typeset(Type::Detail, window)
        .emphasis()
        .text_color(muted)
        .child(name.to_owned())
}
