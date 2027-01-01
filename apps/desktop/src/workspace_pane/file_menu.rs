//! What the menu of a file or a folder does, wherever in the workspace it was opened.

use std::borrow::Cow;
use std::path::Path;

use client_transcript::{FileLink, FileTarget};
use client_ui::{FileAction, FileIs, FileMenu, FilePlace};
use gpui_kit::{App, ClipboardItem, Context, WeakEntity, Window};
use look::Menu;
use protocol::markdown_path::drive_path;
use protocol::model::FilePath;

use super::file_tab::TabTo;
use super::{PaneEvent, WorkspacePane};
use crate::review::ChangedEntry;
use crate::system_opens::{open_with_system, show_in_folder};

/// What a menu is for.
#[derive(Clone)]
pub(crate) struct Listed {
    pub(crate) place: FilePlace,
    pub(crate) is: FileIs,
    pub(crate) path: FilePath,
    pub(crate) opens: Opens,
}

impl Listed {
    pub(crate) fn folder(place: FilePlace, path: &str) -> Self {
        Self { place, is: FileIs::Folder, path: path.into(), opens: Opens::File }
    }
}

#[derive(Clone)]
pub(crate) enum Opens {
    /// The file whole.
    File,
    Diff(ChangedEntry),
    /// Where a link leads, such as to some of its lines, and the folder the link is read from.
    Link(FileLink, Option<String>),
}

/// The pane's menu, for a list of files that it owns.
#[derive(Clone)]
pub(crate) struct FileMenus(WeakEntity<WorkspacePane>);

impl FileMenus {
    pub(super) fn of(cx: &Context<WorkspacePane>) -> Self {
        Self(cx.weak_entity())
    }

    pub(crate) fn of_row(&self, listed: Listed) -> impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static {
        let pane = self.0.clone();
        move |menu, _, cx| rows(&pane, listed.clone(), menu, cx)
    }

    /// What the tab shows is looked up only once its menu opens, since a deletion is found among all the changes.
    pub(super) fn of_tab(self) -> impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static {
        move |menu, _, cx| {
            let listed = self.0.upgrade().and_then(|pane| pane.read(cx).listed_in_tab(cx));
            match listed {
                Some(listed) => rows(&self.0, listed, menu, cx),
                None => menu,
            }
        }
    }

    /// Leaves the menu as it is for a link to nowhere a file could be.
    pub(super) fn of_link(
        &self,
        link: &FileLink,
        folder: Option<&str>,
        place: FilePlace,
        menu: Menu,
        cx: &App,
    ) -> Menu {
        let Some(pane) = self.0.upgrade() else { return menu };
        let Some((path, is)) = pane.read(cx).linked_file(link, folder) else { return menu };
        let opens = Opens::Link(link.clone(), folder.map(ToOwned::to_owned));
        rows(&self.0, Listed { place, is, path, opens }, menu, cx)
    }
}

/// None until the worktree's place is known, which each path is copied or opened from.
fn rows(pane: &WeakEntity<WorkspacePane>, listed: Listed, menu: Menu, cx: &App) -> Menu {
    let Some(here) = pane.upgrade().and_then(|pane| pane.read(cx).worktree_here()) else { return menu };
    let pane = pane.clone();
    FileMenu { place: listed.place, is: listed.is, here }.rows(menu, move |action, window, cx| {
        let _ = pane.update(cx, |pane, cx| pane.act_on_file(action, &listed, window, cx));
    })
}

impl WorkspacePane {
    /// Whether this computer's file manager and apps reach the worktree, once where it is is known.
    fn worktree_here(&self) -> Option<bool> {
        self.worktree()?;
        Some(self.workspace().provider.is_local() && self.linked.on_this_machine())
    }

    fn linked_file(&self, link: &FileLink, folder: Option<&str>) -> Option<(FilePath, FileIs)> {
        let root = self.worktree();
        if let Some(path) = link.in_worktree(root, folder) {
            let is = match link.target {
                // Only a path that ends in a slash says it's a folder before it's opened.
                FileTarget::File if link.path.ends_with('/') || path.is_empty() => FileIs::Folder,
                FileTarget::File | FileTarget::Change => FileIs::File,
                FileTarget::Deletion => FileIs::Deleted,
            };
            return Some((FilePath::Worktree(path), is));
        }
        let absolute = link.outside_file(root).filter(|_| folder.is_none())?;
        Some((FilePath::Outside { absolute }, FileIs::Outside))
    }

    /// From the disk's root, as the worker's system writes it.
    fn full_path(&self, path: &FilePath) -> Option<String> {
        let path = match path {
            FilePath::Worktree(path) => path,
            FilePath::Outside { absolute } => return Some(absolute.clone()),
        };
        let root = self.worktree()?.trim_end_matches(['/', '\\']);
        let full = if path.is_empty() { root.to_owned() } else { format!("{root}/{path}") };
        Some(if drive_path(root) || root.starts_with(r"\\") { full.replace('/', r"\") } else { full })
    }

    fn act_on_file(&mut self, action: FileAction, listed: &Listed, window: &mut Window, cx: &mut Context<Self>) {
        let Listed { place, is, path, opens } = listed;
        let full = self.full_path(path);
        // The worktree's top is known by an empty path.
        let named = if path.as_str().is_empty() { "." } else { path.as_str() };
        let leads_to_it = matches!(action, FileAction::OpenDiff | FileAction::Open | FileAction::ShowInAllFiles);
        if leads_to_it && !self.prepare_file_tab(cx) {
            return;
        }
        match action {
            FileAction::OpenDiff | FileAction::Open => {
                // An image enlarged over the window would hide the file.
                if *place == FilePlace::Picture {
                    look::close_dialog(window, cx);
                }
                match opens {
                    Opens::Diff(entry) if action == FileAction::OpenDiff => self.open_diff(entry.clone(), cx),
                    Opens::Link(link, folder) if action == FileAction::OpenDiff || link.target == FileTarget::File => {
                        self.follow_link(link, folder.as_deref(), cx);
                    }
                    Opens::File | Opens::Diff(_) | Opens::Link(..) => self.go(TabTo::File(path.clone(), None), cx),
                }
            }
            FileAction::ShowInAllFiles => self.show_in_all_files(path.as_str(), cx),
            FileAction::AddToPrompt => {
                let folder = *is == FileIs::Folder && !named.ends_with('/');
                self.write_in_composer(format!("{named}{}", if folder { "/" } else { "" }), cx);
            }
            FileAction::CopyPath => copy(named.to_owned(), cx),
            FileAction::CopyFullPath => full.into_iter().for_each(|full| copy(full, cx)),
            FileAction::ShowInFolder => full.iter().for_each(|full| show_in_folder(Path::new(full), cx)),
            FileAction::OpenInDefaultApp => full.iter().for_each(|full| open_with_system(Path::new(full), cx)),
            FileAction::CloseTab => self.close_file_tab(cx),
        }
    }

    /// Goes where the caret was, apart from the words beside it, and leaves the caret after it to type on. As typing
    /// does, it ends a conversation that has the composer's place. A question there is the person's to answer first.
    fn write_in_composer(&mut self, path: String, cx: &mut Context<Self>) {
        self.write_in_draft("add the file again", cx, move |t, window, cx| {
            if t.transcript().is_some_and(|transcript| transcript.read(cx).question().is_some()) {
                let why = "Answer what the agent is asking, then add the file again.";
                return cx.emit(PaneEvent::Error(why.into()));
            }
            let text = t.composer.text(cx);
            let (before, after) = text.split_at(t.composer.input.read(cx).cursor());
            let apart = |beside: Option<char>| if beside.is_none_or(char::is_whitespace) { "" } else { " " };
            let start = apart(before.chars().next_back());
            let end = if after.starts_with(char::is_whitespace) { "" } else { " " };
            t.leave_to_type(Some(format!("{start}{}{end}", quoted(&path)).into()), window, cx);
        });
    }
}

/// Marked as one name where it has spaces, which an agent would read as several.
fn quoted(path: &str) -> Cow<'_, str> {
    if path.contains(char::is_whitespace) { format!("`{path}`").into() } else { path.into() }
}

fn copy(path: String, cx: &App) {
    cx.write_to_clipboard(ClipboardItem::new_string(path));
}
