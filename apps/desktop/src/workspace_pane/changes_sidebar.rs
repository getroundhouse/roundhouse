use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, IntoElement as _, ParentElement as _, Styled as _, Window, div,
};
use look::Lined as _;
use protocol::model::WorkspaceStatus;

use super::{Diff, FileMenus, Opened, PaneEvent, WorkspacePane};
use crate::all_files::{AllFiles, AllFilesEvent};
use crate::changes::{Changes, ChangesEvent};
use crate::file_comments::{Comments, CommentsEvent};
use crate::file_diff::{FileDiff, FileDiffEvent};
use crate::file_view::{FileView, FileViewEvent};
use crate::review::{ComparisonFiles, ComparisonPanel, Listing, Review, ReviewEvent};
use crate::sidebar_tabs::{self, SidebarTab, TabShown};
use crate::sides::{self, Side, Sidebar};

impl WorkspacePane {
    pub fn changes_open(&self, cx: &App) -> bool {
        Side::Right.state(cx) == Sidebar::Open
    }

    fn tracking_changes(&self, cx: &App) -> bool {
        Side::Right.chosen(cx).sidebar == Sidebar::Open || self.changes_open(cx)
    }

    pub fn toggle_changes(&mut self, cx: &mut Context<Self>) {
        Side::Right.toggle(cx);
        self.load_changes(cx);
        cx.notify();
    }

    /// What the read finds is what the tab clicked is told the workspace changes, which a summary the hub keeps current
    /// says without a read.
    pub fn show_sidebar_tab(&mut self, tab: SidebarTab, cx: &mut Context<Self>) {
        let Some(diff) = &mut self.diff else { return };
        diff.comparison.update(cx, ComparisonPanel::close);
        diff.sidebar_tab.click(tab);
        self.load_changes(cx);
        cx.notify();
    }

    pub fn sidebar_tab(&self) -> Option<SidebarTab> {
        self.diff.as_ref().and_then(|diff| diff.sidebar_tab.tab())
    }

    fn tell_tab(&mut self, tell: impl FnOnce(&mut TabShown), cx: &mut Context<Self>) {
        let Some(diff) = &mut self.diff else { return };
        let before = diff.sidebar_tab.tab();
        tell(&mut diff.sidebar_tab);
        if diff.sidebar_tab.tab() != before {
            self.list_files_if_shown(cx);
            cx.notify();
        }
    }

    /// The hub refuses once the workspace is on its way out, so what was last read of it stays until it's gone.
    pub(super) fn worktree_readable(&self) -> bool {
        self.workspace().status == WorkspaceStatus::Ready
    }

    pub(super) fn tell_review_whether_readable(&self, cx: &mut Context<Self>) {
        let Some(diff) = &self.diff else { return };
        let readable = self.worktree_readable();
        diff.review.update(cx, |r, cx| r.set_worktree_readable(readable, cx));
    }

    pub(super) fn load_changes(&mut self, cx: &mut Context<Self>) {
        if !self.worktree_readable() {
            return;
        }
        // Keep a folded sidebar current so widening the window needs no further worktree event.
        let open = self.tracking_changes(cx);
        match &self.diff {
            Some(diff) if open || diff.tab.is_some() => self.reread_worktree(cx),
            // The changes it starts reading choose the tab, and All files lists its files if it's the one.
            // Wait for the saved comment draft before offering to start another.
            None if open && self.detail().is_some() => self.make_diff(cx),
            Some(_) | None => {}
        }
    }

    /// Whether the file tab has something typed and not saved, which quitting saves first.
    pub(crate) fn has_unsaved(&self, cx: &App) -> bool {
        self.diff.as_ref().is_some_and(|diff| diff.viewer.read(cx).has_unsaved())
    }

    /// Saves what's typed in the file tab, as quitting does. The receiver hears once nothing's left that can be saved.
    pub(crate) fn finish_typing(&mut self, cx: &mut Context<Self>) -> Option<flume::Receiver<()>> {
        self.diff.as_ref()?.viewer.update(cx, FileView::finish)
    }

    pub(super) fn reread_worktree(&mut self, cx: &mut Context<Self>) {
        let Some(diff) = self.diff.as_ref().filter(|_| self.worktree_readable()) else { return };
        diff.review.update(cx, Review::refresh);
        if diff.tab.as_ref().is_some_and(|tab| tab.opened == Opened::File) {
            diff.viewer.update(cx, FileView::refresh);
        }
        self.list_files_if_shown(cx);
    }

    /// The files are listed again only once the pane is on screen, since listing the files of every workspace that
    /// shows All files at every turn would be wasted.
    pub(super) fn turn_ended(&mut self, cx: &mut Context<Self>) {
        if !self.worktree_readable() {
            return;
        }
        if self.being_read() {
            self.reread_worktree(cx);
            return;
        }
        let Some(diff) = &mut self.diff else { return };
        diff.files_behind = true;
        diff.review.update(cx, Review::refresh);
        if diff.tab.as_ref().is_some_and(|tab| tab.opened == Opened::File) {
            diff.viewer.update(cx, FileView::refresh);
        }
    }

    pub(super) fn catch_up_files(&mut self, cx: &mut Context<Self>) {
        if self.diff.as_ref().is_some_and(|diff| diff.files_behind) {
            self.list_files_if_shown(cx);
        }
    }

    /// Lists the files again while All files shows, and not otherwise, since a big repository has thousands.
    fn list_files_if_shown(&mut self, cx: &mut Context<Self>) {
        let shown = self.tracking_changes(cx) && self.sidebar_tab() == Some(SidebarTab::AllFiles);
        let Some(diff) = self.diff.as_mut().filter(|_| shown) else { return };
        diff.files_behind = false;
        diff.all_files.update(cx, AllFiles::refresh);
    }

    pub(super) fn make_diff(&mut self, cx: &mut Context<Self>) {
        let (hub, id) = (self.linked.clone(), self.workspace().id.clone());
        let comments = self.shown.comments().to_vec();
        let readable = self.worktree_readable();
        let review = cx.new(|cx| Review::new(hub.clone(), id.clone(), comments, readable, cx));
        let (links, menus) = (Self::file_links(cx), FileMenus::of(cx));
        let comments = cx.new(|cx| Comments::new(review.clone(), cx));
        let file = cx.new(|cx| FileDiff::new(review.clone(), comments.clone(), links.clone(), cx));
        comments.read(cx).links.follow_records(self.records.clone());
        let viewer = cx.new(|cx| FileView::new(hub.clone(), id.clone(), self.window, links, comments.clone(), cx));
        let changes = cx.new(|cx| Changes::new(review.clone(), menus.clone(), cx));
        let all_files = cx.new(|cx| AllFiles::new(hub, id, review.clone(), menus, cx));
        let (tab, leaving_for, files_behind, sidebar_tab, following) = (None, None, false, TabShown::default(), 0);
        let list = changes.clone();
        let comparison = cx.new(|cx| {
            ComparisonPanel::new(
                &self.shown,
                review.clone(),
                move |window, cx| {
                    let controls = crate::changes::controls(&list, &look::LineText::new(window, cx).code, window, cx);
                    ComparisonFiles { width: Side::Right.width(cx), controls, list: list.clone().into_any_element() }
                },
                cx,
            )
        });
        let diff = Diff {
            review,
            file,
            comments,
            viewer,
            comparison,
            changes,
            all_files,
            sidebar_tab,
            tab,
            leaving_for,
            files_behind,
            following,
        };
        self.follow_file_tab(&diff, cx);
        self.diff = Some(diff);
        // From the hub's summary, where it sends one, rather than waiting for the whole diff.
        self.take_changed_files(cx);
        if let Some(diff) = &self.diff {
            diff.review.update(cx, Review::refresh);
        }
        self.take_writing(cx);
    }

    fn follow_file_tab(&mut self, diff: &Diff, cx: &mut Context<Self>) {
        let selected = cx.observe(&diff.comparison, |_, _, cx| cx.notify());
        let review_events = cx.subscribe(&diff.review, |this, _, event: &ReviewEvent, cx| match event {
            ReviewEvent::Error(message) => {
                cx.emit(PaneEvent::Error(message.clone()));
                this.tell_tab(TabShown::read_failed, cx);
            }
            ReviewEvent::Counted(files) => {
                if this.diff.as_ref().is_some_and(|d| d.review.read(cx).comparison().is_some()) {
                    cx.notify();
                } else {
                    this.tell_tab(|tab| tab.read(*files), cx);
                }
            }
            ReviewEvent::Loaded => this.inspected(cx),
        });
        let file_events = cx.subscribe(&diff.file, |this, _, event: &FileDiffEvent, cx| match event {
            FileDiffEvent::File => this.switch_to_file(cx),
        });
        let comment_events = cx.subscribe(&diff.comments, |this, _, event: &CommentsEvent, cx| match event {
            CommentsEvent::AddToChat(text) => this.add_to_composer(text.clone(), cx),
            CommentsEvent::Writing { at_once } => this.keep_writing(*at_once, cx),
            CommentsEvent::Save(attempt, saving) => this.save_writing(*attempt, saving.clone(), cx),
            CommentsEvent::Recovery { away } => {
                cx.emit(PaneEvent::CommentRecovery { away: *away });
                cx.notify();
            }
            CommentsEvent::Error(message) => cx.emit(PaneEvent::Error(message.clone())),
        });
        let changes_events = cx.subscribe(&diff.changes, |this, _, event: &ChangesEvent, cx| match event {
            ChangesEvent::Open(entry) => this.open_diff(entry.clone(), cx),
        });
        let all_files_events = cx.subscribe(&diff.all_files, |this, _, event: &AllFilesEvent, cx| match event {
            AllFilesEvent::Open(path) => this.open_file(path.to_string(), cx),
            AllFilesEvent::Error(message) => cx.emit(PaneEvent::Error(message.clone())),
        });
        let viewer_events = cx.subscribe(&diff.viewer, |this, _, event: &FileViewEvent, cx| match event {
            FileViewEvent::Diff => this.switch_to_diff(cx),
            FileViewEvent::Saved => this.may_leave(cx),
            FileViewEvent::Blocked | FileViewEvent::Typed => this.stays(),
        });
        self.subscriptions.extend([
            selected,
            review_events,
            file_events,
            comment_events,
            changes_events,
            all_files_events,
            viewer_events,
        ]);
    }

    pub(super) fn take_changed_files(&mut self, cx: &mut Context<Self>) {
        let Some(diff) = &self.diff else { return };
        let summary = self.shown.all().workspace_changes(&self.workspace().id);
        diff.review.update(cx, |r, cx| r.take_summary(summary, cx));
        if self.worktree_readable() {
            diff.viewer.update(cx, |v, cx| v.take_summary(summary, cx));
        }
    }

    /// Its space is kept while the detail is on its way, so the chat stays put as the changes arrive.
    pub(crate) fn lists_changes(&self) -> bool {
        let failed = self.shown.all().workspace_detail_error(&self.workspace().id).is_some();
        self.starting_chat() || self.diff.is_some() || (self.worktree_readable() && !failed)
    }

    /// `None` while none of it shows. It's blank until there's something to show in it.
    pub(super) fn changes_sidebar(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = Side::Right.shown(cx).filter(|_| self.lists_changes())?;
        let column = v_flex().size_full().line_left(cx).bg(look::colors(cx).sidebar);
        let Some(diff) = &self.diff else { return Some(sides::frame(Side::Right, shown, column, cx)) };
        let act = cx.listener(|t, action, _, cx| t.act(*action, cx));
        let doing = client_core::moving::doing(self.workspace().status);
        let busy = self.workspace_change.status(cx).is_waiting();
        let chosen = diff.sidebar_tab.tab();
        let clearance = sides::clearance(sides::AtTheTop::RightSidebar, window, cx).end;
        let reviewing = diff.comparison.read(cx).status(clearance, window, cx);
        let bar = reviewing
            .filter(|_| chosen == Some(SidebarTab::Changes))
            .unwrap_or_else(|| crate::pull_request::bar(&self.pull_request(), busy, doing, act, window, cx));
        let changed = diff.review.read(cx).listing().map(Listing::changed);
        let list = match chosen {
            Some(SidebarTab::Changes) => Some(diff.comparison.clone().into_any_element()),
            Some(SidebarTab::AllFiles) => Some(diff.all_files.clone().into_any_element()),
            None => None,
        };
        let on_pick = cx.listener(|t, tab: &SidebarTab, _, cx| t.show_sidebar_tab(*tab, cx));
        let tabs = sidebar_tabs::bar(chosen, changed, on_pick);
        let contents = v_flex()
            .size_full()
            .opacity(self.arrival.value(cx))
            .child(bar)
            .child(tabs)
            .child(div().flex_1().min_h_0().children(list));
        let column = column.child(contents);
        Some(sides::frame(Side::Right, shown, column, cx))
    }
}
