use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use client_core::{ClientError, Hub};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, EventEmitter, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Window, div, uniform_list,
};
use listed::Listed;
use look::{Typeset as _, folder_icon};
use protocol::client::ErrorCode;
use protocol::client::files::{WorkspaceFiles, WorkspaceFolderRead};
use protocol::model::{WorkspaceId, WorktreeFiles};

use super::listed;
use crate::file_tree::{Folder, List, Row, chain, file_frame, folder_row, split};

#[derive(Clone, Debug)]
pub enum AllFilesEvent {
    Open(SharedString),
    Error(String),
}

pub(super) enum Listing {
    Loading,
    Listed(Listed),
    /// Listing failed, and there was no list from before to keep showing.
    Failed(String),
}

pub struct AllFiles {
    pub(super) hub: Hub,
    pub(super) workspace_id: WorkspaceId,
    pub(super) worktree: Option<Arc<WorktreeFiles>>,
    pub(super) read: BTreeMap<String, Arc<WorktreeFiles>>,
    pub(super) listing: Listing,
    /// They start closed, since a whole repository open at once is too much to look through.
    pub(super) open: HashSet<String>,
    pub(super) showing: Option<SharedString>,
    pub(super) rows: Vec<Row>,
    /// Counts of the lists asked for and the layouts built, so only the newest list and layout are shown.
    pub(super) asks: u64,
    pub(super) builds: u64,
    /// The newest read of each path, so an older one that comes back later is dropped.
    pub(super) reading: HashMap<String, u64>,
    pub(super) reads: u64,
}

impl EventEmitter<AllFilesEvent> for AllFiles {}

impl AllFiles {
    /// Lists nothing until [`Self::refresh`], so a workspace whose All files never shows never asks.
    pub fn new(hub: Hub, workspace_id: WorkspaceId) -> Self {
        Self {
            hub,
            workspace_id,
            worktree: None,
            read: BTreeMap::new(),
            listing: Listing::Loading,
            open: HashSet::new(),
            showing: None,
            rows: Vec::new(),
            asks: 0,
            builds: 0,
            reading: HashMap::new(),
            reads: 0,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn is_open(&self, path: &str) -> bool {
        self.open.contains(path)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn is_listed(&self) -> bool {
        matches!(self.listing, Listing::Listed(_))
    }

    /// Keeps the files shown and the folders open until the new list is ready. A list or a folder asked for on an older
    /// connection is dropped as it's asked for again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.asks += 1;
        let (ask, hub, id) = (self.asks, self.hub.clone(), self.workspace_id.clone());
        cx.spawn(async move |this, cx| {
            let listed = cx.background_spawn(async move { hub.call(WorkspaceFiles { id }) }).await;
            let _ = this.update(cx, |t, cx| {
                if ask != t.asks {
                    return;
                }
                match listed {
                    Ok(files) => {
                        // A folder that's closed is read again when it opens, so what it held is forgotten.
                        t.read.retain(|path, _| t.open.contains(path));
                        let folders: Vec<String> = files.folders.clone();
                        t.worktree = Some(Arc::new(files));
                        t.read_open(&folders, cx);
                        t.lay_out_files(cx);
                    }
                    // With no connection that has caught up. It's listed again once the pane catches up on
                    // the next connection.
                    Err(ClientError::Disconnected) => {}
                    // A list from before is still worth showing.
                    Err(_) if t.worktree.is_some() => {}
                    Err(e) => t.listing = Listing::Failed(client_core::refusals::reason(&e)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn read_open(&mut self, folders: &[String], cx: &mut Context<Self>) {
        let shown: Vec<String> =
            folders.iter().filter(|folder| self.open.contains(*folder) && self.in_view(folder)).cloned().collect();
        for folder in shown {
            self.read_folder(folder, cx);
        }
    }

    pub(super) fn in_view(&self, path: &str) -> bool {
        path.match_indices('/').all(|(at, _)| self.open.contains(&path[..at]))
    }

    pub(super) fn read_folder(&mut self, path: String, cx: &mut Context<Self>) {
        self.reads += 1;
        let read = self.reads;
        self.reading.insert(path.clone(), read);
        let (hub, id, folder) = (self.hub.clone(), self.workspace_id.clone(), path.clone());
        cx.spawn(async move |this, cx| {
            let listed = cx.background_spawn(async move { hub.call(WorkspaceFolderRead { id, path: folder }) }).await;
            let _ = this.update(cx, |t, cx| {
                if t.reading.get(&path) != Some(&read) {
                    return;
                }
                t.reading.remove(&path);
                match listed {
                    Ok(files) => {
                        let folders = files.folders.clone();
                        t.read.insert(path, Arc::new(files));
                        t.read_open(&folders, cx);
                    }
                    // The folder stays as it was, and is read again once the pane catches up on the next connection.
                    Err(ClientError::Disconnected) => {}
                    Err(e) => {
                        t.read.remove(&path);
                        t.open.remove(&path);
                        // One that's gone since it was listed goes from the list when it's listed again.
                        if !matches!(&e, ClientError::Api(api) if api.code == ErrorCode::NotFound) {
                            cx.emit(AllFilesEvent::Error(client_core::refusals::couldnt(&format!("open {path}"), &e)));
                        }
                    }
                }
                // Once, when the last of the folders being read is in.
                if t.reading.is_empty() {
                    t.lay_out_files(cx);
                }
            });
        })
        .detach();
    }

    /// Off the main thread, since a big repository has thousands.
    pub(super) fn lay_out_files(&mut self, cx: &mut Context<Self>) {
        let Some(worktree) = self.worktree.clone() else { return };
        self.builds += 1;
        let (build, read) = (self.builds, self.read.clone());
        cx.spawn(async move |this, cx| {
            let listed = cx.background_spawn(async move { Listed::new(&worktree, &read) }).await;
            let _ = this.update(cx, |t, cx| {
                if build == t.builds {
                    t.listing = Listing::Listed(listed);
                    t.lay_out();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn set_showing(&mut self, path: Option<SharedString>, cx: &mut Context<Self>) {
        self.showing = path;
        cx.notify();
    }

    /// The file whose row is marked as the one the file tab shows.
    #[cfg(any(test, feature = "testing"))]
    pub fn marked(&self) -> Option<SharedString> {
        self.showing.clone()
    }

    /// One whose files weren't listed is read each time it opens, so it shows what's in it now.
    pub(super) fn toggle_folder(&mut self, path: &str, names: &[String], cx: &mut Context<Self>) {
        let folders = chain(path, names);
        if self.open.contains(path) {
            for folder in &folders {
                self.open.remove(folder);
            }
        } else {
            self.open.extend(folders.iter().cloned());
            // The folders it stands for, and any inside them left open, which come into view with it.
            let inside = format!("{path}/");
            let lazy: Vec<String> = match &self.listing {
                Listing::Listed(listed) => listed
                    .folders
                    .iter()
                    .filter(|folder| folders.contains(*folder) || folder.starts_with(&inside))
                    .cloned()
                    .collect(),
                Listing::Loading | Listing::Failed(_) => Vec::new(),
            };
            // Reading one goes on to read each open folder in it, so one inside another isn't read again here.
            let outermost: Vec<String> = lazy
                .iter()
                .filter(|folder| {
                    !lazy
                        .iter()
                        .any(|other| folder.starts_with(other.as_str()) && folder[other.len()..].starts_with('/'))
                })
                .cloned()
                .collect();
            self.read_open(&outermost, cx);
        }
        self.lay_out();
        cx.notify();
    }

    pub(super) fn lay_out(&mut self) {
        let rows = match &self.listing {
            Listing::Listed(listed) => listed.tree.rows(|path| self.open.contains(path)),
            Listing::Loading | Listing::Failed(_) => Vec::new(),
        };
        self.rows = rows;
    }

    pub(super) fn draw_rows(
        &mut self,
        range: Range<usize>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Listing::Listed(listed) = &self.listing else { return Vec::new() };
        let rows = self.rows.get(range).unwrap_or_default();
        // Every name is in the mono font, a file's as a folder's is, since the list is a tree of paths to browse.
        rows.iter()
            .filter_map(|row| match row {
                Row::Folder { path, names, depth, open } => {
                    let (path, names) = (path.clone(), names.clone());
                    let row = folder_row(
                        Folder { id: format!("all-folder-{path}"), names: &names, depth: *depth, open: *open },
                        List::AllFiles,
                        folder_icon(*open, window, cx),
                        window,
                        cx,
                    )
                    .on_click(cx.listener(move |t, _, _, cx| t.toggle_folder(&path, &names, cx)));
                    Some(row.into_any_element())
                }
                Row::File { index, depth } => {
                    let path = listed.paths.get(*index)?.clone();
                    let showing = self.showing.as_ref() == Some(&path);
                    let name = split(&path).1.to_string();
                    let row = file_frame(format!("all-file-{path}"), &path, *depth, showing, window, cx)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .typeset_code(window, cx)
                                .child(name),
                        )
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(AllFilesEvent::Open(path.clone()))));
                    Some(row.into_any_element())
                }
            })
            .collect()
    }
}

impl Render for AllFiles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let truncated = matches!(&self.listing, Listing::Listed(listed) if listed.truncated);
        let body = match &self.listing {
            Listing::Loading => look::nothing_to_show("Loading…").into_any_element(),
            Listing::Failed(message) => {
                look::nothing_to_show(format!("Couldn't list the files: {message}")).into_any_element()
            }
            Listing::Listed(_) if self.rows.is_empty() => look::nothing_to_show("No files").into_any_element(),
            Listing::Listed(_) => uniform_list(
                "all-files",
                self.rows.len(),
                cx.processor(|t, range, window, cx| t.draw_rows(range, window, cx)),
            )
            .flex_1()
            .w_full()
            .p(look::ROWS_INSET)
            .into_any_element(),
        };
        v_flex()
            .size_full()
            .when(truncated, |d| {
                d.child(look::banner(look::BannerKind::Note).child("There are so many files that some aren't shown"))
            })
            .child(body)
    }
}
