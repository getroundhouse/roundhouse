//! Resolving names from the chat before opening a file, diff or folder.

use client_core::{ClientError, refusals};
use client_transcript::{FileLink, FileTarget};
use gpui_kit::Context;
use protocol::attachment::Attachment;
use protocol::client::ErrorCode;
use protocol::client::attachments::{AttachmentsClient, Location};
use protocol::client::files::WorkspaceFolderRead;
use protocol::model::{ChatId, FilePath};

use super::file_tab::TabTo;
use super::{FileMenus, PaneEvent, WorkspacePane};
use crate::sidebar_tabs::SidebarTab;
use crate::sides::Side;

impl WorkspacePane {
    pub(super) fn file_links(cx: &Context<Self>) -> client_transcript::FileLinks {
        let (pane, menus) = (cx.weak_entity(), FileMenus::of(cx));
        client_transcript::FileLinks::new(move |link, folder, cx| {
            let _ = pane.update(cx, |pane, cx| pane.follow_link(link, folder, cx));
        })
        .with_menu(move |link, folder, place, menu, _, cx| menus.of_link(link, folder, place, menu, cx))
    }

    pub(super) fn prepare_file_tab(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.worktree_readable() || self.detail().is_none() {
            cx.emit(PaneEvent::Error("This workspace's files aren't available".into()));
            return false;
        }
        if self.diff.is_none() {
            self.make_diff(cx);
        }
        true
    }

    /// Two attachments with the same name can have different paths, since the worker numbers them as it writes them.
    pub(super) fn open_attachment(&mut self, chat: &ChatId, file: &Attachment, cx: &mut Context<Self>) {
        if !self.prepare_file_tab(cx) {
            return;
        }
        let (name, round) = (file.name.clone(), self.linked.round());
        let locate = self.linked.send(|api: AttachmentsClient| api.location(chat.clone(), file.id.clone()));
        let missing = format!("no attachment {}", file.id);
        self.follow(locate, cx, move |pane, result, cx| {
            let path = match result {
                Ok(Location::Placed(path)) => path,
                Ok(Location::NotPlaced) => {
                    return cx.emit(PaneEvent::Error(format!("{name} hasn't been saved in this workspace")));
                }
                Ok(Location::NotFound) => {
                    let why = refusals::couldnt_because(&format!("open {name}"), &missing);
                    return cx.emit(PaneEvent::Error(why));
                }
                Err(e) => {
                    let e = ClientError::from(e);
                    if e.is_unsupported() && pane.linked.round() == round {
                        pane.attachment_links_unsupported = Some(round);
                        pane.refresh_chat_file_links(cx);
                    }
                    return cx.emit(PaneEvent::Error(refusals::couldnt(&format!("open {name}"), &e)));
                }
            };
            let link = FileLink::from_worker(&path, None);
            let Some(path) = link.in_worktree(pane.worktree(), None) else {
                return cx.emit(PaneEvent::Error(format!("{name} isn't in this worktree")));
            };
            pane.open_file(path, cx);
        });
    }

    /// A link doesn't say whether it names a file or a folder, so one without a line is read as a folder first, and
    /// opened as a file where the worker says it isn't one. A path ending in a slash is only ever a folder.
    pub(super) fn follow_link(&mut self, link: &FileLink, folder: Option<&str>, cx: &mut Context<Self>) {
        if !self.prepare_file_tab(cx) {
            return;
        }
        let root = self.worktree();
        let Some(path) = link.in_worktree(root, folder) else {
            if folder.is_none()
                && let Some(absolute) = link.outside_file(root)
            {
                return self.go(TabTo::File(FilePath::Outside { absolute }, link.lines.clone()), cx);
            }
            return cx.emit(PaneEvent::Error(format!("{} isn't in this worktree", link.path)));
        };
        if link.target != FileTarget::File {
            return self.inspect(
                path.into(),
                link.lines.as_ref().map(|lines| *lines.start()),
                link.target == FileTarget::Deletion,
                cx,
            );
        }
        if let Some(lines) = &link.lines {
            return self.go(TabTo::File(FilePath::Worktree(path), Some(lines.clone())), cx);
        }
        // The worker reads no folder by an empty path, and the top is always one.
        if path.is_empty() {
            return self.show_in_all_files(&path, cx);
        }
        let folder = WorkspaceFolderRead { id: self.workspace().id.clone(), path: path.clone() };
        let (named, only_a_folder) = (link.path.clone(), link.path.ends_with('/'));
        let read = self.linked.ask(folder);
        self.follow(async move { read.recv().await }, cx, move |pane, read, cx| match read {
            Ok(_) => pane.show_in_all_files(&path, cx),
            Err(ClientError::Api(e)) if matches!(e.code, ErrorCode::NotFound | ErrorCode::InvalidRequest) => {
                if only_a_folder {
                    cx.emit(PaneEvent::Error(format!("{named} isn't a folder in this worktree")));
                } else {
                    pane.open_file(path, cx);
                }
            }
            Err(e) => cx.emit(PaneEvent::Error(refusals::couldnt(&format!("open {named}"), &e))),
        });
    }

    fn follow<T: 'static>(
        &mut self,
        reply: impl Future<Output = T> + 'static,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        let Some(diff) = &mut self.diff else { return };
        diff.drop_pending_link();
        let ask = diff.following;
        cx.spawn(async move |this, cx| {
            let read = reply.await;
            let _ = this.update(cx, |pane, cx| {
                if pane.diff.as_ref().is_some_and(|diff| diff.following == ask) {
                    then(pane, read, cx);
                }
            });
        })
        .detach();
    }

    /// A save the tab was waiting on no longer moves it, as going anywhere else drops that.
    pub(super) fn show_in_all_files(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(diff) = &mut self.diff else { return };
        diff.leaving_for = None;
        diff.drop_pending_link();
        diff.all_files.update(cx, |all, cx| all.reveal(path, cx));
        // Whether the sidebar shows is the app's, so it's opened only for the workspace on screen.
        if self.drawn() && !self.changes_open(cx) {
            Side::Right.toggle(cx);
        }
        self.show_sidebar_tab(SidebarTab::AllFiles, cx);
    }
}
