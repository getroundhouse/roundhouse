//! Clicking another file shows that one in the same tab, so reviewing a branch never leaves a trail of tabs.

use std::num::NonZeroU32;
use std::path::PathBuf;

use client_core::ClientError;
use gpui_kit::component::{Icon, IconName};
use gpui_kit::{AnyElement, Context, IntoElement as _, SharedString, Window};
use look::IconSizing as _;
use protocol::attachment::Attachment;
use protocol::client::attachments::{AttachmentLocate, AttachmentLocation};
use protocol::client::files::WorkspaceFolderRead;
use protocol::client::{ErrorCode, Request};
use protocol::model::SessionId;
use transcript::FileLink;

use super::{PaneEvent, Showing, WorkspacePane, tab};
use crate::file_diff::FileDiff;
use crate::file_view::{FileView, Leaving};
use crate::review::ChangedEntry;
use crate::sidebar_tabs::SidebarTab;
use crate::sides::Side;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    /// Opened from the diff, of the untracked file at its path or not, as `untracked` says, since one path can be two
    /// changed files, as a file taken out of git's index and left in the worktree is.
    Diff { untracked: bool },
    /// The file as it is in the worktree.
    File,
}

pub(super) struct FileTab {
    pub(super) path: SharedString,
    pub(super) opened: Opened,
    pub(super) in_front: bool,
}

/// Where the file tab goes, as asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum TabTo {
    File(SharedString, Option<NonZeroU32>),
    Diff(ChangedEntry),
    Close,
}

impl TabTo {
    fn tab(&self) -> Option<(Opened, &SharedString)> {
        match self {
            Self::File(path, _) => Some((Opened::File, path)),
            Self::Diff(entry) => Some((Opened::Diff { untracked: entry.untracked }, &entry.path)),
            Self::Close => None,
        }
    }
}

impl WorkspacePane {
    pub(super) fn file_links(cx: &Context<Self>) -> transcript::FileLinks {
        let pane = cx.weak_entity();
        transcript::FileLinks::new(move |link, folder, cx| {
            let _ = pane.update(cx, |pane, cx| pane.follow_link(link, folder, cx));
        })
    }

    fn prepare_file_tab(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.worktree_readable() {
            cx.emit(PaneEvent::Error("This workspace's files aren't available".into()));
            return false;
        }
        if self.diff.is_none() {
            self.make_diff(cx);
        }
        true
    }

    /// Two attachments with the same name can have different paths, since the worker numbers them as it writes them.
    pub(super) fn open_attachment(&mut self, chat: &SessionId, file: &Attachment, cx: &mut Context<Self>) {
        if !self.prepare_file_tab(cx) {
            return;
        }
        let locate = AttachmentLocate { session_id: chat.clone(), id: file.id.clone() };
        let (name, round) = (file.name.clone(), self.linked.round());
        self.follow(locate, cx, move |pane, result, cx| {
            let path = match result {
                Ok(AttachmentLocation { path: Some(path) }) => path,
                Ok(AttachmentLocation { path: None }) => {
                    return cx.emit(PaneEvent::Error(format!("{name} hasn't been saved in this workspace")));
                }
                Err(e) => {
                    if e.is_unsupported() && pane.linked.round() == round {
                        pane.attachment_links_unsupported = Some(round);
                        pane.refresh_chat_file_links(cx);
                    }
                    return cx.emit(PaneEvent::Error(client_core::refusals::couldnt(&format!("open {name}"), &e)));
                }
            };
            let link = FileLink::from_worker(&path, None);
            let Some(path) = link.in_worktree(pane.workspace().path.as_deref(), None) else {
                return cx.emit(PaneEvent::Error(format!("{name} isn't in this worktree")));
            };
            pane.open_file(path.into(), cx);
        });
    }

    /// A link doesn't say whether it names a file or a folder, so one without a line is read as a folder first, and
    /// opened as a file where the worker says it isn't one. A path ending in a slash is only ever a folder.
    fn follow_link(&mut self, link: &FileLink, folder: Option<&str>, cx: &mut Context<Self>) {
        if !self.prepare_file_tab(cx) {
            return;
        }
        let Some(path) = link.in_worktree(self.workspace().path.as_deref(), folder) else {
            return cx.emit(PaneEvent::Error(format!("{} isn't in this worktree", link.path)));
        };
        if link.line.is_some() {
            return self.go(TabTo::File(path.into(), link.line), cx);
        }
        // The worker reads no folder by an empty path, and the top is always one.
        if path.is_empty() {
            return self.reveal_folder(&path, cx);
        }
        let folder = WorkspaceFolderRead { id: self.workspace().id.clone(), path: path.clone() };
        let (named, only_a_folder) = (link.path.clone(), link.path.ends_with('/'));
        self.follow(folder, cx, move |pane, read, cx| match read {
            Ok(_) => pane.reveal_folder(&path, cx),
            Err(ClientError::Api(e)) if matches!(e.code, ErrorCode::NotFound | ErrorCode::InvalidRequest) => {
                if only_a_folder {
                    cx.emit(PaneEvent::Error(format!("{named} isn't a folder in this worktree")));
                } else {
                    pane.open_file(path.into(), cx);
                }
            }
            Err(e) => cx.emit(PaneEvent::Error(client_core::refusals::couldnt(&format!("open {named}"), &e))),
        });
    }

    fn follow<R: Request + Send + 'static>(
        &mut self,
        request: R,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Result<R::Reply, ClientError>, &mut Context<Self>) + 'static,
    ) {
        let Some(diff) = &mut self.diff else { return };
        diff.following += 1;
        let (ask, reply) = (diff.following, self.linked.ask(request));
        cx.spawn(async move |this, cx| {
            let read = reply.recv().await;
            let _ = this.update(cx, |pane, cx| {
                if pane.diff.as_ref().is_some_and(|diff| diff.following == ask) {
                    then(pane, read, cx);
                }
            });
        })
        .detach();
    }

    /// A save the tab was waiting on no longer moves it, as going anywhere else drops that.
    fn reveal_folder(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(diff) = &mut self.diff else { return };
        diff.leaving_for = None;
        diff.following += 1;
        diff.all_files.update(cx, |all, cx| all.reveal_folder(path, cx));
        // Whether the sidebar shows is the app's, so it's opened only for the workspace on screen.
        if self.drawn() && !self.changes_open(cx) {
            Side::Right.toggle(cx);
        }
        self.show_sidebar_tab(SidebarTab::AllFiles, cx);
    }

    pub fn file_tab(&self) -> Option<SharedString> {
        self.diff.as_ref()?.tab.as_ref().map(|tab| tab.path.clone())
    }

    pub fn file_tab_opened(&self) -> Option<Opened> {
        self.diff.as_ref()?.tab.as_ref().map(|tab| tab.opened)
    }

    pub fn open_diff(&mut self, entry: ChangedEntry, cx: &mut Context<Self>) {
        self.go(TabTo::Diff(entry), cx);
    }

    pub fn open_file(&mut self, path: SharedString, cx: &mut Context<Self>) {
        self.go(TabTo::File(path, None), cx);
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
    fn go(&mut self, to: TabTo, cx: &mut Context<Self>) {
        if self.drawn() && Side::Right.over(cx) {
            crate::sides::dismiss(cx);
        }
        let Some(diff) = &mut self.diff else { return };
        let here = diff.tab.as_ref().map(|tab| (tab.opened, &tab.path));
        // Asking to go anywhere replaces where a leave waiting was to go, or a link being followed, and asking for the
        // file shown drops it.
        diff.leaving_for = None;
        diff.following += 1;
        if here == to.tab() && here.is_some() {
            if let TabTo::File(_, Some(line)) = to {
                diff.viewer.update(cx, |viewer, cx| viewer.show_linked_line(line, cx));
            }
            return self.bring_to_front(Showing::File, cx);
        }
        let leaving = match here {
            Some((Opened::File, _)) => diff.viewer.update(cx, FileView::leave),
            Some((Opened::Diff { .. }, _)) | None => Leaving::Now,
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
    /// worktree to read it from.
    pub(super) fn file_tab_follows(&mut self, cx: &mut Context<Self>) {
        let in_front = self.in_front() && self.worktree_readable();
        if let Some(diff) = &self.diff {
            diff.viewer.update(cx, |v, cx| v.set_in_front(in_front, cx));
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
        let worktree_here = workspace.provider.is_local().then(|| workspace.path.clone().map(PathBuf::from)).flatten();
        let changes = self.shown.all().workspace_changes(&workspace.id);
        let Some(diff) = &mut self.diff else { return };
        let in_front = diff.tab.as_ref().is_some_and(|tab| tab.in_front);
        let tab = to.tab().map(|(opened, path)| (opened, path.clone()));
        diff.tab = tab.clone().map(|(opened, path)| FileTab { path, opened, in_front });
        let (diffed, viewed) = match tab {
            Some((Opened::Diff { untracked }, path)) => (Some(ChangedEntry { path, untracked }), None),
            Some((Opened::File, path)) => (None, Some(path)),
            None => (None, None),
        };
        diff.review.update(cx, |r, cx| r.show_diff_of(diffed.clone(), cx));
        diff.file.update(cx, |f, cx| f.show(diffed.as_ref().map(|entry| entry.path.clone()), cx));
        diff.changes.update(cx, |c, cx| c.set_showing(diffed, cx));
        diff.viewer.update(cx, |v, cx| {
            v.set_worktree_here(worktree_here);
            v.show(viewed.clone(), changes, cx);
            if let TabTo::File(_, Some(line)) = to {
                v.show_linked_line(*line, cx);
            }
        });
        diff.all_files.update(cx, |a, cx| a.set_showing(viewed, cx));
        match to {
            TabTo::File(..) | TabTo::Diff(_) => self.bring_to_front(Showing::File, cx),
            TabTo::Close => {
                diff.file.update(cx, FileDiff::fold_all);
                self.bring_to_front(Showing::Chat, cx);
            }
        }
    }

    /// Adds `text` to the composer on a new line, and shows the chat with the composer ready to say more.
    pub(super) fn add_to_composer(&mut self, text: String, cx: &mut Context<Self>) {
        self.show_chat(cx);
        self.with_window(cx, move |t, window, cx| {
            let typed = t.composer.text(cx);
            let joined = if typed.trim().is_empty() { text } else { format!("{}\n{text}", typed.trim_end()) };
            t.composer.restore_at_end(joined, window, cx);
            t.keep_typed(true, cx);
        });
    }

    /// Its name is in italics, because it's replaced rather than added to.
    pub(super) fn file_tab_element(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (path, opened) = (self.file_tab()?, self.file_tab_opened()?);
        let name = path.rsplit('/').next().unwrap_or_default().to_string();
        let selected = self.showing() == Showing::File;
        let label = match opened {
            Opened::Diff { .. } => format!("Diff of {path}"),
            Opened::File => path.to_string(),
        };
        let close = tab::close_button("close-file-tab", "Close file tab", cx, |t, _, cx| t.close_file_tab(cx));
        let tab = look::tab("show-file-tab", name, look::TabWidth::Even)
            .label(label)
            .mark(Icon::new(IconName::File).sized(look::IconSize::Large, window))
            .replaced()
            .showing(selected)
            .closes(close)
            .on_click(cx.listener(|t, _, _, cx| t.show_file_tab(cx)));
        // Two files can share a name, so the whole path is on the bar under the tab.
        Some(tab.into_any_element())
    }
}
