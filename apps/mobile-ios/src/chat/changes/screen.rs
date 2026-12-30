use client_core::records::Snapshot;
use client_core::{FollowedWorkspace, Hub, RecordsFeed};
use client_ui::review::Review;
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render, ScrollStrategy,
    Styled as _, Subscription, UniformListScrollHandle, Window, div,
};
use look::{IconSize, IconSizing as _, Lined as _, LinesKind, RowSize, Space, Type, Typeset as _};
use protocol::client::chat_lists::WorkspaceRow;
use protocol::model::{Head, Observed, WorkspaceStatus};

use super::files::Listing;
use super::reader::Reader;
use crate::chat::ChatView;
use crate::chat::over::Front;
use crate::chrome;

pub(crate) enum ChangesEvent {
    ReturnToChat,
    Retry,
}

impl EventEmitter<ChangesEvent> for Changes {}

pub(crate) struct Changes {
    following: FollowedWorkspace,
    source: Entity<Review>,
    records: Snapshot,
    pub(super) listing: Listing,
    pub(super) filter: Entity<InputState>,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) reader: Option<Entity<Reader>>,
    _typing: Subscription,
}

impl ChatView {
    pub(in crate::chat) fn changes_row(&self, window: &Window, cx: &Context<Self>) -> Option<impl IntoElement> {
        let review = self.changes.read(cx);
        let total = review.total();
        if total == 0 || self.workspace.status != WorkspaceStatus::Ready {
            return None;
        }
        let row = look::list_row("changes", RowSize::Regular)
            .button(format!("Changes, {}", review.count()))
            .opens()
            .on_click(cx.listener(|chat, _, window, cx| {
                window.blur(cx);
                chat.changes.update(cx, |changes, cx| changes.resume(window, cx));
                chat.over.front = Front::Changes;
                chat.showing_changed(cx);
                cx.notify();
            }))
            .child(Icon::new(IconName::Files).sized(IconSize::Regular, window).text_color(look::colors(cx).current))
            .child(div().emphasis().child("Changes"))
            .child(
                div()
                    .typeset(Type::Detail, window)
                    .text_color(look::colors(cx).text_muted)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(review.count()),
            )
            .child(review.totals());
        Some(div().w_full().flex_none().line_over(cx).px(Space::Small).child(row))
    }
}

pub(super) const FILTER: &str = "Filter changed files";

impl Changes {
    pub(crate) fn new(
        workspace: &WorkspaceRow,
        hub: Hub,
        feed: &RecordsFeed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(FILTER));
        let typing = cx.subscribe(&filter, |review: &mut Self, field, event, cx| {
            if matches!(event, InputEvent::Change) {
                review.listing.filter(field.read(cx).value().trim());
                review.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
        });
        let following = feed.follow_workspace(&workspace.id);
        let records = feed.snapshot();
        let source = cx.new(|cx| Review::new(hub, workspace.id.clone(), vec![], false, cx));
        let mut view = Self {
            following,
            source,
            records,
            filter,
            _typing: typing,
            listing: Listing::default(),
            scroll: UniformListScrollHandle::new(),
            reader: None,
        };
        view.list_again(cx);
        view
    }

    pub(super) fn base(&self) -> Option<&str> {
        self.records.workspace_detail(self.following.workspace())?.base_ref.as_deref()
    }

    pub(in crate::chat) fn warning(
        &self,
        retry: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Option<look::Banner> {
        let error = self.records.workspace_detail_error(self.following.workspace())?;
        let again =
            look::button("retry-workspace-detail", look::ButtonKind::Main, chrome::TAPPED, "Try again").on_click(retry);
        Some(chrome::workspace_error("refresh this workspace", error).answer(again))
    }

    fn workspace(&self) -> Option<&WorkspaceRow> {
        self.records.workspace(self.following.workspace())
    }

    pub(super) fn branch(&self) -> String {
        let Some(workspace) = self.workspace() else { return String::new() };
        match self.records.workspace_branches(workspace).map(|branches| &branches.head) {
            Some(Head::Branch { name }) => name.to_string(),
            Some(Head::Detached { commit }) => commit.to_string(),
            Some(Head::Unknown) | None => workspace.branch.to_string(),
        }
    }

    pub(super) fn left_out(&self) -> usize {
        self.listing.total.saturating_sub(self.listing.files.len())
    }

    pub(super) fn total(&self) -> usize {
        self.listing.total
    }

    pub(super) fn count(&self) -> String {
        let total = self.total();
        if total == 1 { "1 file".into() } else { format!("{total} files") }
    }

    pub(super) fn totals(&self) -> look::LinesChanged {
        let (added, removed) = self.listing.totals;
        let stale = matches!(self.records.workspace_changes(self.following.workspace()), Some(Observed::AsOf { .. }));
        look::lines_changed(LinesKind::Workspace, added, removed).as_last_read(stale)
    }

    fn list_again(&mut self, cx: &mut Context<Self>) {
        let summary = self.records.workspace_changes(self.following.workspace());
        // The desktop can keep an unlisted file open. The phone goes back to the list, without requesting it again.
        if let Some(reader) = &self.reader
            && let Some(Observed::Current { value } | Observed::AsOf { value, .. }) = summary
            && reader.read(cx).entry.in_summary(value).is_none()
        {
            self.reader = None;
            self.source.update(cx, |source, cx| source.show_diff_of(None, cx));
        }
        self.source.update(cx, |source, cx| source.take_summary(summary, cx));
        let source = self.source.read(cx);
        if let Some(listing) = source.listing() {
            self.listing.replace(listing, source.totals());
        }
    }

    pub(crate) fn sync(&mut self, records: &Snapshot, reconnected: bool, active: bool, cx: &mut Context<Self>) -> bool {
        let changes = records.changes_since(&self.records);
        let id = self.following.workspace();
        let relisted = changes.workspace_changes(id);
        if !relisted && !changes.workspace(id) && !changes.workspace_branches(id) && !reconnected {
            return false;
        }
        let ready = records.workspace(id).is_some_and(|w| w.status == WorkspaceStatus::Ready);
        self.source.update(cx, |source, cx| source.set_worktree_readable(active && ready, cx));
        // Keep the last list while the new subscription catches up.
        self.records = records.clone();
        if relisted && records.workspace_changes(id).is_some() {
            self.list_again(cx);
        }
        if self.reader.is_some() && self.position(cx).is_none() {
            self.close_file(cx);
        } else if reconnected && active {
            self.source.update(cx, Review::refresh);
        }
        cx.notify();
        true
    }

    pub(super) fn position(&self, cx: &gpui_kit::App) -> Option<(usize, usize)> {
        self.listing.position(&self.reader.as_ref()?.read(cx).entry)
    }

    pub(super) fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(file) = self.listing.files.get(index) else { return };
        let entry = file.entry();
        self.source.update(cx, |source, cx| source.show_diff_of(Some(entry.clone()), cx));
        let reader = cx.new(|cx| Reader::new(self.source.clone(), entry, cx));
        cx.observe(&reader, |_, _, cx| cx.notify()).detach();
        self.reader = Some(reader);
        cx.notify();
    }

    fn close_file(&mut self, cx: &mut Context<Self>) {
        self.reader = None;
        self.source.update(cx, |source, cx| source.show_diff_of(None, cx));
        cx.notify();
    }

    fn resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.source.update(cx, |source, cx| {
            source.set_worktree_readable(true, cx);
            source.refresh(cx);
        });
        if let Some(reader) = &self.reader {
            reader.update(cx, Reader::show_file);
        } else if self.total() == 1 {
            if self.listing.matches.is_empty() {
                self.filter.update(cx, |field, cx| field.set_value("", window, cx));
                self.listing.filter("");
            }
            self.select(0, cx);
        }
        cx.notify();
    }

    pub(super) fn chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
        self.source.update(cx, |source, cx| source.set_worktree_readable(false, cx));
        cx.emit(ChangesEvent::ReturnToChat);
    }
}

impl Render for Changes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let insets = crate::safe_area::insets(window, cx);
        let warning = self.warning(cx.listener(|_, _, _, cx| cx.emit(ChangesEvent::Retry)));
        let screen = crate::safe_area::screen(window, cx).pt(insets.safe_area.top).children(warning);
        if self.reader.is_some() {
            let back = chrome::back(cx, |view: &mut Self, _, cx| {
                view.close_file(cx);
            });
            let top = back.labelled_button("Changes");
            self.reading(back.by_swiping(screen).child(top_bar(top, cx)), window, cx)
        } else {
            let back = chrome::back(cx, Self::chat);
            let screen = back.by_swiping(screen).pb(insets.effective().bottom);
            self.files(screen, back.labelled_button("Chat"), window, cx)
        }
    }
}

fn top_bar(back: look::Button, cx: &Context<Changes>) -> gpui_kit::Div {
    let chat = look::button("diff-chat", look::ButtonKind::Borderless, chrome::TAPPED, "Chat")
        .icon(IconName::MessageSquare)
        .on_click(cx.listener(|view, _, window, cx| view.chat(window, cx)));
    gpui_kit::component::h_flex().flex_none().justify_between().child(back).child(chat)
}
