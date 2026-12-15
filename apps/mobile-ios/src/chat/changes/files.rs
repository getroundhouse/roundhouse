use std::collections::HashSet;
use std::ops::Range;

use client_ui::patch::FileStatus;
use client_ui::review::{ChangedEntry, ChangedRow};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, IntoElement as _, ParentElement as _, SharedString, Styled as _, Window, div,
    uniform_list,
};
use look::{FieldKind, IconSize, IconSizing as _, LinesKind, RowSize, Space, Type, Typeset as _};

use super::screen::{Changes, FILTER};
use crate::chrome;

#[derive(Default)]
pub(super) struct Listing {
    pub(super) total: usize,
    pub(super) totals: (usize, usize),
    pub(super) files: Vec<ChangedRow>,
    query: String,
    closed: HashSet<String>,
    closed_in_search: HashSet<String>,
    rows: Vec<Row>,
    /// Indices in the order the file arrows visit, including matches in a folded folder.
    pub(super) matches: Vec<usize>,
}

enum Row {
    Folder { name: String, count: usize },
    File(usize),
}

pub(super) fn parts(file: &ChangedRow) -> (&str, &str) {
    file.path.rsplit_once('/').unwrap_or(("", &file.path))
}

impl Listing {
    pub(super) fn replace(&mut self, listing: &client_ui::review::Listing, totals: (usize, usize)) {
        self.total = listing.changed();
        self.totals = totals;
        let mut files = listing.rows.to_vec();
        files.sort_by(|a, b| parts(a).cmp(&parts(b)));
        self.files = files;
        self.rebuild();
    }

    pub(super) fn position(&self, entry: &ChangedEntry) -> Option<(usize, usize)> {
        let wanted = entry.path.rsplit_once('/').unwrap_or(("", &entry.path));
        let first = self.matches.partition_point(|&index| parts(&self.files[index]) < wanted);
        let same_path = self.matches[first..].iter().take_while(|&&index| self.files[index].path == entry.path);
        let shared = same_path.clone().nth(1).is_some();
        same_path.enumerate().find_map(|(offset, &index)| {
            let file = &self.files[index];
            entry.is(&file.path, file.untracked, shared).then_some((index, first + offset))
        })
    }

    pub(super) fn filter(&mut self, query: &str) {
        self.closed_in_search.clear();
        self.query = query.to_lowercase();
        self.rebuild();
    }

    fn closed(&self, name: &str) -> bool {
        if self.query.is_empty() { self.closed.contains(name) } else { self.closed_in_search.contains(name) }
    }

    fn toggle(&mut self, name: &str) {
        let closed = if self.query.is_empty() { &mut self.closed } else { &mut self.closed_in_search };
        if !closed.remove(name) {
            closed.insert(name.to_owned());
        }
        self.rebuild();
    }

    fn rebuild(&mut self) {
        self.rows.clear();
        self.matches.clear();
        let mut offset = 0;
        for group in self.files.chunk_by(|a, b| parts(a).0 == parts(b).0) {
            let folder = parts(&group[0]).0;
            let start = self.matches.len();
            let index = offset;
            offset += group.len();
            for (i, file) in group.iter().enumerate() {
                if self.query.is_empty() || file.path.to_lowercase().contains(&self.query) {
                    self.matches.push(index + i);
                }
            }
            let count = self.matches.len() - start;
            if count == 0 {
                continue;
            }
            if !folder.is_empty() {
                self.rows.push(Row::Folder { name: folder.to_owned(), count });
            }
            if !self.closed(folder) {
                self.rows.extend(self.matches[start..].iter().copied().map(Row::File));
            }
        }
    }
}

impl Changes {
    pub(super) fn files(&self, screen: Div, back: look::Button, window: &Window, cx: &Context<Self>) -> Div {
        let workspace = self.workspace();
        let base = workspace.and_then(|w| w.base_ref.as_deref()).unwrap_or("HEAD");
        let colors = look::colors(cx);
        let nav = h_flex().flex_none().justify_between().child(back).child(
            h_flex()
                .min_w_0()
                .gap(Space::XSmall)
                .pr(Space::Large)
                .text_color(colors.text_muted)
                .child(Icon::new(IconName::GitBranch).sized(IconSize::Small, window))
                .child(div().truncate().typeset_code(window, cx).child(self.branch())),
        );
        let title = h_flex()
            .justify_between()
            .child(div().typeset(Type::PageTitle, window).child("Changes"))
            .child(self.totals());
        let caption = format!("{} compared with {base}", self.count());
        let heading = v_flex().child(title).child(detail(caption, window, cx));
        let search = look::field("changes-filter", &self.filter, FieldKind::Boxed, chrome::TAPPED)
            .icon(gpui_kit::component::IconName::Search)
            .accessibility_label(FILTER);
        let head = v_flex()
            .flex_none()
            .px(Space::Large)
            .pt(Space::Small)
            .pb(Space::Medium)
            .gap(Space::Medium)
            .child(heading)
            .child(search);
        let list = if self.listing.rows.is_empty() {
            let message = if self.total() == 0 { "No changes yet" } else { "No matching files" };
            chrome::empty(message, "")
        } else {
            uniform_list(
                "changed-files",
                self.listing.rows.len(),
                cx.processor(|view, range, window, cx| view.draw_rows(range, window, cx)),
            )
            .track_scroll(&self.scroll)
            .flex_1()
            .w_full()
            .into_any_element()
        };
        let left = self.left_out();
        screen.child(nav).child(head).child(list).when(left > 0, |screen| {
            let noun = if left == 1 { "file" } else { "files" };
            screen.child(detail(format!("{left} more {noun} not shown"), window, cx).p(Space::Large))
        })
    }

    fn draw_rows(&self, range: Range<usize>, window: &Window, cx: &Context<Self>) -> Vec<AnyElement> {
        self.listing
            .rows
            .get(range)
            .unwrap_or_default()
            .iter()
            .map(|row| match row {
                Row::Folder { name, count } => {
                    let closed = self.listing.closed(name);
                    let icon = if closed { IconName::ChevronRight } else { IconName::ChevronDown };
                    let folder = name.clone();
                    let toggle = look::list_row(SharedString::from(format!("folder-{name}")), RowSize::Regular)
                        .button(format!("{} {name}", if closed { "Expand" } else { "Collapse" }))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.listing.toggle(&folder);
                            cx.notify();
                        }))
                        .child(Icon::new(icon).sized(IconSize::Small, window))
                        .child(div().typeset_code(window, cx).truncate().flex_1().min_w_0().child(name.clone()))
                        .child(look::count(look::CountKind::HowMany, *count));
                    div()
                        .bg(look::colors(cx).inset)
                        .text_color(look::colors(cx).text_muted)
                        .px(Space::Small)
                        .child(toggle)
                        .into_any_element()
                }
                Row::File(index) => {
                    let index = *index;
                    let file = &self.listing.files[index];
                    let item = file_row(file, index, window, cx).on_click(cx.listener(move |view, _, window, cx| {
                        window.blur(cx);
                        view.select(index, cx);
                    }));
                    div().px(look::ROWS_INSET).child(item).into_any_element()
                }
            })
            .collect()
    }
}

pub(super) fn detail(text: String, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).truncate().child(text)
}

pub(super) fn counts(file: &ChangedRow) -> look::LinesChanged {
    look::lines_changed(LinesKind::Plain, file.added, file.removed)
}

fn file_row(file: &ChangedRow, index: usize, window: &Window, cx: &App) -> look::ListRow {
    let colors = look::colors(cx);
    let (icon, color, status) = match file.status {
        FileStatus::Removed => (IconName::CircleMinus, colors.removed, "Deleted"),
        FileStatus::Added => (IconName::FilePlus, colors.added, "Added"),
        FileStatus::Renamed => (IconName::ArrowLeftRight, colors.text_muted, "Renamed"),
        FileStatus::Copied => (IconName::Files, colors.text_muted, "Copied"),
        FileStatus::Modified => (IconName::FilePen, colors.modified, "Modified"),
    };
    look::list_row(SharedString::from(format!("changed-{index}")), RowSize::Regular)
        .listed(format!("{status} {}", file.path))
        .opens()
        .indent(Space::Medium.size())
        .child(Icon::new(icon).sized(IconSize::Regular, window).text_color(color))
        .child(div().flex_1().min_w_0().truncate().child(parts(file).1.to_owned()))
        .child(counts(file))
}
