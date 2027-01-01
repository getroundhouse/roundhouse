//! Clicking another file shows that one in the same tab, so reviewing a branch never leaves a trail of tabs.

use std::num::NonZeroU32;
use std::ops::RangeInclusive;
use std::path::PathBuf;

use client_ui::{FileIs, FilePlace};
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Context, IntoElement as _, SharedString, Window};
use look::IconSizing as _;
use protocol::model::FilePath;

use super::{FileMenus, Listed, Opens, Showing, WorkspacePane, tab};
use crate::file_diff::FileDiff;
use crate::file_view::{FileView, Leaving};
use crate::patch::FileStatus;
use crate::review::{ChangedEntry, ComparisonPanel, Diffed};
use crate::sides::Side;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    /// Opened from the diff, of the untracked file at its path or not, as `untracked` says, since one path can be two
    /// changed files, as a file taken out of git's index and left in the worktree is.
    Diff { untracked: bool },
    /// The current file on the worker.
    File,
}

pub(super) struct FileTab {
    pub(super) path: FilePath,
    pub(super) opened: Opened,
    pub(super) in_front: bool,
    /// Where the tab goes if the diff an edit asked for turns out to have nothing in it.
    falls_back_to: Option<TabTo>,
}

/// Where the file tab goes, as asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum TabTo {
    File(FilePath, Option<RangeInclusive<NonZeroU32>>),
    Diff(ChangedEntry),
    Inspect(ChangedEntry, Option<NonZeroU32>),
    /// The file an edit named, at the line it changed, where the workspace's diff has nothing of the file: it's as
    /// the base has it again, or git ignores it.
    NoDiff(SharedString, Option<NonZeroU32>),
    Close,
}

impl TabTo {
    fn tab(&self) -> Option<(Opened, FilePath)> {
        match self {
            Self::File(path, _) => Some((Opened::File, path.clone())),
            Self::NoDiff(path, _) => Some((Opened::File, FilePath::from(path.as_ref()))),
            Self::Diff(entry) | Self::Inspect(entry, _) => {
                Some((Opened::Diff { untracked: entry.untracked }, FilePath::from(entry.path.as_ref())))
            }
            Self::Close => None,
        }
    }

    fn falls_back_to(&self) -> Option<Self> {
        match self {
            Self::Inspect(entry, line) => Some(Self::NoDiff(entry.path.clone(), *line)),
            _ => None,
        }
    }
}

impl WorkspacePane {
    pub fn file_tab(&self) -> Option<SharedString> {
        self.diff.as_ref()?.tab.as_ref().map(|tab| tab.path.as_str().to_owned().into())
    }

    pub fn file_tab_opened(&self) -> Option<Opened> {
        self.diff.as_ref()?.tab.as_ref().map(|tab| tab.opened)
    }

    pub(super) fn inspect(
        &mut self,
        path: SharedString,
        line: Option<NonZeroU32>,
        deletion: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(diff) = &self.diff else { return };
        diff.comparison.update(cx, ComparisonPanel::home);
        let entry = diff
            .review
            .read(cx)
            .listing()
            .and_then(|list| {
                list.rows
                    .iter()
                    .filter(|r| r.path == path)
                    .min_by_key(|r| (r.status == FileStatus::Removed) != deletion)
            })
            .map_or(ChangedEntry { path, untracked: false }, crate::review::ChangedRow::entry);
        self.go(TabTo::Inspect(entry, line), cx);
    }

    pub(super) fn switch_to_diff(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.file_tab() else { return };
        let line = self
            .diff
            .as_ref()
            .and_then(|d| d.viewer.read(cx).lines_shown(cx))
            .and_then(|lines| NonZeroU32::new(u32::try_from(lines.read(cx).place(cx) + 1).ok()?));
        self.inspect(path, line, false, cx);
    }

    pub(super) fn switch_to_file(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.file_tab() else { return };
        let Some(diff) = &self.diff else { return };
        let line = diff.file.read(cx).current_line(cx).filter(|line| {
            diff.viewer.read(cx).lines_shown(cx).is_none_or(|lines| lines.read(cx).place(cx) + 1 != line.get() as usize)
        });
        self.go(TabTo::File(path.as_ref().into(), line.map(|n| n..=n)), cx);
    }

    pub(super) fn inspected(&mut self, cx: &mut Context<Self>) {
        let Some(diff) = &mut self.diff else { return };
        let Some(tab) = diff.tab.as_mut().filter(|t| t.falls_back_to.is_some()) else { return };
        let result = diff.review.read(cx).diffed();
        if matches!(result, Diffed::Loading) {
            return;
        }
        let unchanged = matches!(result, Diffed::Unchanged);
        if let Some(file) = tab.falls_back_to.take().filter(|_| unchanged) {
            self.move_file_tab(&file, cx);
        }
    }

    pub fn open_diff(&mut self, entry: ChangedEntry, cx: &mut Context<Self>) {
        self.go(TabTo::Diff(entry), cx);
    }

    pub fn open_file(&mut self, path: String, cx: &mut Context<Self>) {
        self.go(TabTo::File(FilePath::Worktree(path), None), cx);
    }

    pub fn show_file_tab(&mut self, cx: &mut Context<Self>) {
        self.bring_to_front(Showing::File, cx);
    }

    pub fn close_file_tab(&mut self, cx: &mut Context<Self>) {
        self.go(TabTo::Close, cx);
    }

    /// Asks the file the tab shows whether it can be left, and goes where `to` says once it can. Until then the tab,
    /// the sidebar's marked row and what's in front stay as they are, and while what's typed can't be saved, the file
    /// stays shown.
    pub(super) fn go(&mut self, to: TabTo, cx: &mut Context<Self>) {
        if self.drawn() && Side::Right.over(cx) {
            crate::sides::dismiss(cx);
        }
        let Some(diff) = &mut self.diff else { return };
        // Asking for the file already shown also drops a pending leave or link.
        diff.leaving_for = None;
        diff.drop_pending_link();
        if let Some(tab) = &mut diff.tab
            && to.tab().is_some_and(|(opened, path)| tab.opened == opened && tab.path == path)
        {
            tab.falls_back_to = to.falls_back_to();
            match to {
                TabTo::File(_, Some(lines)) => diff.viewer.update(cx, |viewer, cx| viewer.show_linked_lines(lines, cx)),
                TabTo::File(FilePath::Outside { .. }, None) => diff.viewer.update(cx, FileView::refresh),
                TabTo::Inspect(_, Some(line)) => diff.file.update(cx, |file, cx| file.near(line, cx)),
                _ => {}
            }
            self.bring_to_front(Showing::File, cx);
            return self.inspected(cx);
        }
        let leaving = match diff.tab.as_ref().map(|tab| tab.opened) {
            Some(Opened::File) => diff.viewer.update(cx, FileView::leave),
            Some(Opened::Diff { .. }) | None => Leaving::Now,
        };
        match leaving {
            Leaving::Now => self.move_file_tab(&to, cx),
            Leaving::Later => diff.leaving_for = Some(to),
            Leaving::Kept => self.bring_to_front(Showing::File, cx),
        }
    }

    /// Going elsewhere drops a leave waiting for what's typed to be saved, so a file that's moved to once its save is
    /// in only ever moves while the file tab is in front, and never takes another tab's place.
    pub(super) fn leave_dropped_unless_in_front(&mut self) {
        if !self.in_front() {
            self.stays();
        }
    }

    /// The file the tab shows can be left for where it was asked to go, now that what's typed in it is saved. Another
    /// tab or workspace coming in front since dropped where it was to go.
    pub(super) fn may_leave(&mut self, cx: &mut Context<Self>) {
        if let Some(to) = self.diff.as_mut().and_then(|diff| diff.leaving_for.take()) {
            self.move_file_tab(&to, cx);
        }
    }

    fn in_front(&self) -> bool {
        self.drawn() && self.showing() == Showing::File
    }

    /// The file is read for the summary of the workspace's changes only while its tab is in front, and while there's a
    /// worktree to read it from. Hiding the pane or losing the worktree also drops any pending link.
    pub(super) fn file_tab_follows(&mut self, cx: &mut Context<Self>) {
        let available = self.drawn() && self.worktree_readable();
        let in_front = available && self.showing() == Showing::File;
        if let Some(diff) = &mut self.diff {
            if !available {
                diff.drop_pending_link();
            }
            let viewing = in_front && diff.tab.as_ref().is_some_and(|tab| tab.opened == Opened::File);
            diff.viewer.update(cx, |v, cx| v.set_in_front(viewing, cx));
        }
    }

    /// What's typed in the file the tab shows can't be saved, or the person typed in it again or went elsewhere, so it
    /// stays, and where it was asked to go is dropped.
    pub(super) fn stays(&mut self) {
        if let Some(diff) = &mut self.diff {
            diff.leaving_for = None;
        }
    }

    /// The only way the tab's file changes, so the tab's view and the sidebar's marked row always say the same file.
    fn move_file_tab(&mut self, to: &TabTo, cx: &mut Context<Self>) {
        let workspace = self.workspace();
        let worktree_here = self.worktree().filter(|_| workspace.provider.is_local()).map(PathBuf::from);
        let changes = self.shown.all().workspace_changes(&workspace.id);
        let Some(diff) = &mut self.diff else { return };
        let in_front = diff.tab.as_ref().is_some_and(|tab| tab.in_front);
        diff.tab = to.tab().map(|(opened, path)| FileTab { path, opened, in_front, falls_back_to: to.falls_back_to() });
        let diffed = match to {
            TabTo::Diff(entry) | TabTo::Inspect(entry, _) => Some(entry.clone()),
            TabTo::File(..) | TabTo::NoDiff(..) | TabTo::Close => None,
        };
        let viewed = diff.tab.as_ref().filter(|tab| tab.opened == Opened::File).map(|tab| &tab.path);
        diff.review.update(cx, |r, cx| r.show_diff_of(diffed.clone(), cx));
        diff.file.update(cx, |f, cx| f.show(diffed.as_ref().map(|entry| entry.path.clone()), cx));
        if let TabTo::Inspect(_, Some(line)) = to {
            diff.file.update(cx, |f, cx| f.near(*line, cx));
        }
        diff.changes.update(cx, |c, cx| c.set_showing(diffed.clone(), cx));
        diff.viewer.update(cx, |v, cx| {
            v.set_worktree_here(worktree_here);
            if diffed.as_ref().is_none_or(|entry| Some(entry.path.as_ref()) != v.path()) {
                v.show(viewed.cloned(), changes, cx);
            }
            match to {
                TabTo::File(_, Some(lines)) => v.show_linked_lines(lines.clone(), cx),
                TabTo::NoDiff(_, line) => v.show_edited_line(*line, cx),
                _ => {}
            }
        });
        let marked = match viewed {
            Some(FilePath::Worktree(path)) => Some(path.clone().into()),
            Some(FilePath::Outside { .. }) | None => None,
        };
        diff.all_files.update(cx, |a, cx| a.set_showing(marked, cx));
        match to {
            TabTo::NoDiff(..) if !in_front => cx.notify(),
            TabTo::NoDiff(..) | TabTo::File(..) | TabTo::Diff(_) | TabTo::Inspect(..) => {
                self.bring_to_front(Showing::File, cx);
            }
            TabTo::Close => {
                diff.file.update(cx, FileDiff::fold_all);
                self.bring_to_front(Showing::Chat, cx);
            }
        }
    }

    pub(crate) fn comment_recovery<'a>(&self, cx: &'a App) -> Option<CommentRecovery<'a>> {
        let diff = self.diff.as_ref()?;
        let comments = diff.comments.read(cx);
        let draft = comments.draft.as_ref()?;
        let title = comments.problem(cx)?;
        let at = &draft.position;
        let on_tab = diff.tab.as_ref().is_some_and(|tab| {
            tab.path.as_str() == at.path.as_ref()
                && match tab.opened {
                    Opened::File => {
                        crate::file_comments::current_line(at.side, at.line, at.range).is_some()
                            && diff.viewer.read(cx).lines_shown(cx).is_some()
                    }
                    Opened::Diff { .. } => diff.file.read(cx).worktree(cx) && diff.file.read(cx).shows_lines(cx),
                }
        });
        Some(CommentRecovery { attempt: comments.attempt, draft, title, on_tab })
    }

    /// An action can outlive the draft or a later attempt to save it.
    pub(crate) fn comment_recovery_for<'a>(&self, attempt: u64, cx: &'a App) -> Option<CommentRecovery<'a>> {
        self.comment_recovery(cx).filter(|r| r.attempt == attempt)
    }

    pub(crate) fn show_comment(&mut self, attempt: u64, cx: &mut Context<Self>) {
        let Some(recovery) = self.comment_recovery_for(attempt, cx) else { return };
        let at = recovery.draft.position.clone();
        let on_tab = recovery.on_tab;
        let Some(diff) = &self.diff else { return };
        diff.comments.update(cx, |comments, cx| {
            comments.reveal = true;
            cx.notify();
        });
        if on_tab {
            self.show_file_tab(cx);
        } else if let Some(line) =
            crate::file_comments::current_line(at.side, at.line, at.range).and_then(NonZeroU32::new)
            && at.range.is_none_or(|r| r.old.is_none())
        {
            self.go(TabTo::File(FilePath::Worktree(at.path.to_string()), Some(line..=line)), cx);
        } else {
            diff.comparison.update(cx, ComparisonPanel::home);
            self.open_diff(ChangedEntry { path: at.path, untracked: false }, cx);
        }
    }

    /// Its name is in italics, because it's replaced rather than added to.
    pub(super) fn file_tab_element(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (path, opened) = (self.file_tab()?, self.file_tab_opened()?);
        let name = path.rsplit('/').next().unwrap_or_default().to_string();
        let selected = self.showing() == Showing::File;
        let mut label = match opened {
            Opened::Diff { .. } => format!("Diff of {path}"),
            Opened::File => path.to_string(),
        };
        let close = tab::close_button("close-file-tab", "Close file tab", cx, |t, _, cx| t.close_file_tab(cx));
        let recovery = self.comment_recovery(cx).filter(|r| r.on_tab);
        if let Some(recovery) = &recovery {
            label = format!("{label}. {}. Show comment", recovery.title);
        }
        let attempt = recovery.map(|r| r.attempt);
        let tab = look::tab("show-file-tab", name, look::TabWidth::Even)
            .label(label)
            .when(attempt.is_some(), |tab| tab.after(client_ui::line_comment::warning(window, cx)))
            .mark(Icon::new(IconName::File).sized(look::IconSize::Large, window))
            .replaced()
            .showing(selected)
            .closes(close)
            .on_click(cx.listener(move |t, _, _, cx| {
                if let Some(attempt) = attempt {
                    t.show_comment(attempt, cx);
                } else {
                    t.show_file_tab(cx);
                }
            }));
        // Two files can share a name, so the whole path is on the bar under the tab.
        Some(tab.right_click_menu(FileMenus::of(cx).of_tab()).into_any_element())
    }

    pub(super) fn listed_in_tab(&self, cx: &App) -> Option<Listed> {
        let diff = self.diff.as_ref()?;
        let tab = diff.tab.as_ref()?;
        let is = match (&tab.path, tab.opened) {
            (FilePath::Outside { .. }, _) => FileIs::Outside,
            (FilePath::Worktree(path), Opened::Diff { untracked }) => {
                let entry = ChangedEntry { path: path.clone().into(), untracked };
                let status = diff.review.read(cx).listing()?.row(&entry).map(|row| row.status);
                if status == Some(FileStatus::Removed) { FileIs::Deleted } else { FileIs::File }
            }
            (FilePath::Worktree(_), Opened::File) => FileIs::File,
        };
        Some(Listed { place: FilePlace::Tab, is, path: tab.path.clone(), opens: Opens::File })
    }
}

pub(crate) struct CommentRecovery<'a> {
    pub(crate) attempt: u64,
    pub(crate) draft: &'a crate::file_comments::Draft,
    pub(crate) title: &'static str,
    pub(crate) on_tab: bool,
}
