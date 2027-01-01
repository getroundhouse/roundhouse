use std::collections::HashSet;
use std::ops::Range;

use client_ui::{FileIs, FilePlace};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, EventEmitter, InteractiveElement as _, IntoElement, ParentElement,
    Render, Role, SharedString, StatefulInteractiveElement as _, Styled, Subscription, TestSupportExt as _,
    UniformListScrollHandle, Window, div,
};
use look::{IconSizing as _, LineText, Placed, Typeset as _};
use rows::Layout;

use super::rows;
use crate::file_tree::{
    Folder, List, Row, SCROLLBAR_ROOM, chain, changes_file_frame, comments_mark, file_list, folder_row, split,
};
use crate::patch::FileStatus;
use crate::review::{ChangedEntry, ChangedRow, Review};
use crate::shared_choice::{choose, chosen};
use crate::workspace_pane::{FileMenus, Listed, Opens};

#[derive(Clone, Debug)]
pub enum ChangesEvent {
    Open(ChangedEntry),
}

fn layout(cx: &App) -> Layout {
    chosen(cx)
}

fn toggle_layout(cx: &mut App) {
    let next = match layout(cx) {
        Layout::List => Layout::Tree,
        Layout::Tree => Layout::List,
    };
    choose(next, cx);
}

pub struct Changes {
    pub(super) review: Entity<Review>,
    menus: FileMenus,
    pub(super) showing: Option<ChangedEntry>,
    pub(super) closed: HashSet<String>,
    /// Laid out again only when the files, the layout or the folders closed change, since a branch can change
    /// thousands of files.
    pub(super) rows: Vec<Row>,
    scroll: UniformListScrollHandle,
    pub(super) laid_out: Option<Layout>,
    pub(super) _observing: Subscription,
}

impl EventEmitter<ChangesEvent> for Changes {}

impl Changes {
    pub(crate) fn new(review: Entity<Review>, menus: FileMenus, cx: &mut Context<Self>) -> Self {
        let observing = cx.observe(&review, |t, _, cx| {
            t.laid_out = None;
            cx.notify();
        });
        Self {
            review,
            menus,
            showing: None,
            closed: HashSet::new(),
            rows: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            laid_out: None,
            _observing: observing,
        }
    }

    pub fn set_showing(&mut self, entry: Option<ChangedEntry>, cx: &mut Context<Self>) {
        self.showing = entry;
        cx.notify();
    }

    /// The changed file whose row is marked as the one the file tab shows.
    #[cfg(any(test, feature = "testing"))]
    pub fn marked(&self) -> Option<SharedString> {
        self.showing.as_ref().map(|entry| entry.path.clone())
    }

    /// Each folder it stands for too, so it stays closed if a new file splits it.
    pub(super) fn toggle_folder(&mut self, path: &str, names: &[String], cx: &mut Context<Self>) {
        let folders = chain(path, names);
        if self.closed.contains(path) {
            for folder in &folders {
                self.closed.remove(folder);
            }
        } else {
            self.closed.extend(folders);
        }
        self.laid_out = None;
        cx.notify();
    }

    pub(super) fn draw_rows(
        &mut self,
        range: Range<usize>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (open, layout) = (self.showing.clone(), layout(cx));
        let line_text = LineText::new(window, cx);
        let rows: Vec<Row> = self.rows.get(range).map_or_default(<[Row]>::to_vec);
        // Only the files in view, rather than every file the branch changes.
        let (files, commented) = {
            let review = self.review.read(cx);
            let files = review.listing().map_or_default(|listing| &*listing.rows);
            let file = |row: &Row| match row {
                Row::File { index, .. } => {
                    // Listed in order of path, the tracked file before the untracked one.
                    let at = |other: Option<usize>, file: &ChangedRow| {
                        other.and_then(|other| files.get(other)).is_some_and(|other| other.path == file.path)
                    };
                    files.get(*index).map(|file| {
                        let (before, after) = (at(index.checked_sub(1), file), at(index.checked_add(1), file));
                        (file.clone(), Twins { second: before, shared: before || after })
                    })
                }
                Row::Folder { .. } => None,
            };
            let in_view: Vec<Option<(ChangedRow, Twins)>> = rows.iter().map(file).collect();
            let comments = if review.tip_commit().is_some() { &[][..] } else { &review.comments };
            (in_view, comments_mark::commented(files, comments))
        };
        rows.into_iter()
            .zip(files)
            .filter_map(|(row, file)| match row {
                Row::Folder { path, names, depth, open } => Some(
                    folder_row(
                        Folder { id: format!("folder-{path}"), names: &names, depth, open, chosen: false },
                        List::Changes,
                        plain_folder(open, window, cx),
                        window,
                        cx,
                    )
                    // An open folder's files show their own marks.
                    .children(comments_mark::mark(
                        &path,
                        if open { 0 } else { comments_mark::in_folder(&commented, &path) },
                        &line_text,
                        window,
                        cx,
                    ))
                    .right_click_menu(self.menus.of_row(Listed::folder(FilePlace::Changed, &path)))
                    .on_click(cx.listener(move |t, _, _, cx| t.toggle_folder(&path, &names, cx)))
                    .into_any_element(),
                ),
                Row::File { depth, .. } => {
                    let (file, twins) = file?;
                    let showing = open.as_ref().is_some_and(|open| open.is(&file.path, file.untracked, twins.shared));
                    let comments = commented.get(file.path.as_ref()).copied().unwrap_or_default();
                    let drawn = Drawn { id: row_id(&file.path, twins.second), depth, showing, comments };
                    let menu = self.menus.of_row(Listed {
                        place: FilePlace::Changed,
                        is: if file.status == FileStatus::Removed { FileIs::Deleted } else { FileIs::File },
                        path: file.path.as_ref().into(),
                        opens: Opens::Diff(file.entry()),
                    });
                    let row = file_row(&file, drawn, layout, &line_text, window, cx).right_click_menu(menu);
                    Some(row.into_any_element())
                }
            })
            .collect()
    }
}

impl Render for Changes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = layout(cx);
        let review = self.review.read(cx);
        let listing = review.listing().cloned();
        let changed = listing.as_ref().map(|listing| {
            if self.laid_out != Some(layout) {
                self.rows = rows(layout, listing.rows.iter().map(|file| file.path.as_ref()), &self.closed);
                self.laid_out = Some(layout);
            }
            listing.changed()
        });
        let body = match changed {
            None => look::nothing_to_show("Loading…").into_any_element(),
            Some(0) if review.summary_unknown() => look::nothing_to_show(
                "Changes unavailable. If the project folder moved, put it back in its original location.",
            )
            .id("changes-status")
            .into_any_element(),
            Some(0) => look::nothing_to_show("No changes yet").id("changes-status").into_any_element(),
            Some(_) => file_list(
                "changed-files",
                self.rows.len(),
                &self.scroll,
                cx.processor(|t, range, window, cx| t.draw_rows(range, window, cx)),
            ),
        };
        v_flex().size_full().child(body).children(
            listing.filter(|listing| listing.left_out > 0).map(|listing| left_out(listing.left_out, window, cx)),
        )
    }
}

/// The files it counts aren't read, so a click does nothing. Its words are a status to assistive apps, since the kit
/// tells them nothing of plain text.
fn left_out(count: u64, window: &Window, cx: &App) -> AnyElement {
    let files = if count == 1 { "file" } else { "files" };
    let says = SharedString::from(format!("{} more {files} not shown", written_counts::whole(count)));
    let words = div()
        .id("changed-files-left-out-words")
        .role(Role::Status)
        .aria_label(says.clone())
        .typeset(look::Type::Body, window)
        .text_color(look::colors(cx).text_muted)
        .child(says)
        .test_support();
    let row = look::list_row("changed-files-left-out", look::RowSize::Small).child(words);
    div().flex_none().px(look::ROWS_INSET).pb(look::ROWS_INSET).child(row).into_any_element()
}

pub(crate) fn controls(changes: &Entity<Changes>, code: &Placed, window: &Window, cx: &App) -> AnyElement {
    let review = changes.read(cx).review.read(cx);
    let (added, removed) = review.totals();
    let tree = layout(cx) == Layout::Tree;
    let changes = changes.downgrade();
    h_flex()
        .flex_none()
        .gap(look::Space::Small)
        // Line up the button's icon with the file status marks below it.
        .mr(SCROLLBAR_ROOM.size() - look::ControlSize::Regular.inset(window))
        .when(review.listing().is_some() && !review.summary_unknown(), |bar| {
            bar.child(look::lines_changed(look::LinesKind::Plain, added, removed).placed(code))
        })
        .child(
            look::icon_button(
                "changes-layout",
                look::ButtonKind::Borderless,
                look::ControlSize::Regular,
                Lucide::ListTree,
            )
            .on(tree)
            .tooltip(if tree { "Show as a list" } else { "Show in folders" })
            .on_click(move |_, _, cx| {
                toggle_layout(cx);
                let _ = changes.update(cx, |_, cx| cx.notify());
            }),
        )
        .into_any_element()
}

/// A modified file's is yellow, as review tools show it.
fn status_icon(status: FileStatus, window: &Window, cx: &App) -> Icon {
    let colors = look::colors(cx);
    let (icon, color) = match status {
        FileStatus::Added => (Lucide::SquarePlus, colors.text_muted),
        FileStatus::Removed => (Lucide::SquareMinus, colors.text_muted),
        FileStatus::Renamed | FileStatus::Copied => (Lucide::SquareArrowRight, colors.text_muted),
        FileStatus::Modified => (Lucide::SquareDot, colors.modified),
    };
    Icon::new(icon).sized(look::IconSize::Small, window).text_color(color)
}

/// Whether a changed file's row shares its path with another's, and is the second of them, as the untracked one is.
#[derive(Clone, Copy)]
struct Twins {
    shared: bool,
    second: bool,
}

/// A file taken out of git's index and left in the worktree has a tracked and an untracked row, so the untracked
/// one's ends `:untracked`.
fn row_id(path: &str, twinned: bool) -> String {
    if twinned { format!("file-{path}:untracked") } else { format!("file-{path}") }
}

/// Where a file's row is in the list, and what it shows that the file doesn't say.
struct Drawn {
    id: String,
    depth: usize,
    showing: bool,
    comments: usize,
}

fn file_row(
    file: &ChangedRow,
    drawn: Drawn,
    layout: Layout,
    line_text: &LineText,
    window: &Window,
    cx: &mut Context<Changes>,
) -> look::ListRow {
    let Drawn { id, depth, showing, comments } = drawn;
    let muted = look::colors(cx).text_muted;
    let path = file.path.clone();
    let (folders, name) = split(&path);
    let (folders, name) = (folders.to_string(), name.to_string());
    let label = line_text
        .body
        .set(h_flex())
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        // The folders give way before the name does.
        .when(layout == Layout::List && !folders.is_empty(), |d| {
            d.child(div().flex_shrink(1.0).min_w_0().overflow_hidden().text_ellipsis().text_color(muted).child(folders))
        })
        .child(div().flex_shrink_0().child(name));
    let status = status_icon(file.status, window, cx);
    let comments = comments_mark::mark(&path, comments, line_text, window, cx);
    let entry = file.entry();
    let frame = match layout {
        Layout::List => look::list_row(ElementId::Name(id.into()), look::RowSize::Small).chosen(showing),
        Layout::Tree => changes_file_frame(id, depth, showing, window),
    };
    frame
        .child(label)
        .child(
            h_flex()
                .flex_none()
                .gap(look::Space::Small)
                .children(comments)
                .child(look::lines_changed(look::LinesKind::Plain, file.added, file.removed).placed(&line_text.code))
                .child(status),
        )
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(ChangesEvent::Open(entry.clone()))))
}

/// A folder icon as big as All files' folders, since it stands for its row too.
fn plain_folder(open: bool, window: &Window, cx: &App) -> Icon {
    let folder = if open { IconName::FolderOpen } else { IconName::FolderClosed };
    Icon::new(folder).sized(look::IconSize::Large, window).text_color(look::colors(cx).text_muted)
}
