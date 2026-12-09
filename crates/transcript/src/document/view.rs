use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use client_core::Hub;
use gpui_kit::base::text::editor_host::TableCellAt;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, FocusHandle, Focusable, HighlightStyle, Hsla, IntoElement,
    ListAlignment, ListOffset, ListState, ParentElement as _, Pixels, Render, SharedString, StrikethroughStyle,
    StyleRefinement, Styled, Task, Window, div, list, px,
};
use protocol::model::WorkspaceId;

use super::changes::{Change, changed};
use super::tables::{Mark, TableMarks};
use crate::linked_images::{LinkedImages, ReadFrom};
use crate::rows::in_column;
use crate::selection::{Scrolled, Scroller, Selection, Way};
use crate::step_keys::{Steps, with_step_keys};
use crate::stops::{Within, stop_beside};
use crate::texts::{Draws, Marked, Of, TextAt, Texts, TopBlock, Written, top_blocks};

/// How far past the window blocks are drawn, so one scrolled into sight is drawn already.
const OVERDRAW: f32 = 400.0;

/// Only the blocks in sight are drawn, each as one text, since a document drawn whole costs every frame what
/// all its blocks do.
pub struct Document {
    texts: Texts,
    pub(super) selection: Selection,
    focus: FocusHandle,
    pub(super) list: ListState,
    shown: Option<Shown>,
    cutting: Option<Task<()>>,
    /// Only a document of a worktree's file draws the images it points to, from beside it there.
    worktree: Option<(Hub, WorkspaceId)>,
    files: Option<crate::FileLinks>,
}

struct Shown {
    name: SharedString,
    blocks: Rc<[(TopBlock, Change)]>,
    /// Kept as the same name is shown again, and made again for another.
    images: Option<LinkedImages<()>>,
}

impl Focusable for Document {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Document {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let (texts, selection) = texts(&focus, cx);
        let list = ListState::new(0, ListAlignment::Top, px(OVERDRAW));
        Self { texts, selection, focus, list, shown: None, cutting: None, worktree: None, files: None }
    }

    #[must_use]
    pub fn with_file_links(mut self, files: crate::FileLinks) -> Self {
        self.files = Some(files);
        self
    }

    /// Reads a Markdown file's linked images from the same worktree.
    pub fn of_worktree(hub: Hub, workspace: WorkspaceId, cx: &mut Context<Self>) -> Self {
        Self { worktree: Some((hub, workspace)), ..Self::new(cx) }
    }

    /// The images shown are read again, in case they changed in the worktree.
    pub fn read_images_again(&mut self, cx: &mut Context<Self>) {
        if let Some(images) = self.images() {
            images.read_again(cx);
            // So one that couldn't be read is asked for again.
            cx.notify();
        }
    }

    /// When a connection to the hub has caught up again, which a picture that couldn't be read is asked for again on.
    pub fn caught_up_again(&mut self, cx: &mut Context<Self>) {
        if let Some(images) = self.images() {
            images.caught_up_again(cx);
            cx.notify();
        }
    }

    /// Stops showing the file, and lets go of its pictures.
    fn let_go(&mut self, cx: &mut Context<Self>) {
        if let Some(images) = self.shown.take().and_then(|shown| shown.images) {
            images.release(cx);
        }
    }

    fn images(&self) -> Option<LinkedImages<()>> {
        self.shown.as_ref()?.images.clone()
    }

    /// Another name starts it at its top, and the same one, read again, keeps where it's scrolled to. What was selected
    /// goes, since the blocks it was in may not be there now.
    pub fn show(&mut self, name: SharedString, text: SharedString, cx: &mut Context<Self>) {
        self.cut(name, cx, move || top_blocks(&text).into_iter().map(|block| (block, Change::Kept)).collect());
    }

    /// A block that changed shows as it was, then as it is.
    pub fn show_changes(&mut self, name: SharedString, was: SharedString, is: SharedString, cx: &mut Context<Self>) {
        self.cut(name, cx, move || changed(&was, &is));
    }

    fn cut(
        &mut self,
        name: SharedString,
        cx: &mut Context<Self>,
        cut: impl FnOnce() -> Vec<(TopBlock, Change)> + Send + 'static,
    ) {
        // Another's blocks aren't shown under its name while it's cut.
        if self.shown.as_ref().is_some_and(|shown| shown.name != name) {
            self.let_go(cx);
            self.list.reset(0);
            cx.notify();
        }
        let cutting = cx.background_spawn(async move { cut() });
        self.cutting = Some(cx.spawn(async move |this, cx| {
            let blocks: Rc<[(TopBlock, Change)]> = cutting.await.into();
            let _ = this.update(cx, |this, cx| this.shown(name, blocks, cx));
        }));
    }

    fn shown(&mut self, name: SharedString, blocks: Rc<[(TopBlock, Change)]>, cx: &mut Context<Self>) {
        let (texts, mut selection) = texts(&self.focus, cx);
        for (ix, (block, _)) in blocks.iter().enumerate() {
            texts.read_ahead(element(&name, ix), at(ix), block.leaves.clone());
        }
        let folder = name.rsplit_once('/').map_or("", |(folder, _)| folder);
        selection.file_links = self.files.as_ref().map(|files| files.in_folder(folder));
        (self.texts, self.selection) = (texts, selection);
        // The list's splice moves where it's scrolled to the top of what it replaces, so it's put back.
        if self.shown.as_ref().is_some_and(|shown| shown.name != name) {
            self.let_go(cx);
        }
        let was = self.shown.take();
        let top = was.is_some().then(|| self.list.logical_scroll_top());
        self.list.reset(blocks.len());
        if let Some(top) = top {
            self.list.scroll_to(top);
        }
        let images = match was {
            Some(was) => was.images,
            None => self.images_of(folder, cx),
        };
        self.shown = Some(Shown { name, blocks, images });
        cx.notify();
    }

    fn images_of(&self, folder: &str, cx: &mut Context<Self>) -> Option<LinkedImages<()>> {
        let (hub, workspace) = self.worktree.clone()?;
        let folder = folder.to_string();
        let this = cx.weak_entity();
        // Every block is measured again, keeping where the list is scrolled to, since a picture read again says nothing
        // of which blocks drew it.
        let arrived = move |_, cx: &mut App| {
            let _ = this.update(cx, |document, cx| {
                document.list.remeasure_items(0..document.list.item_count());
                cx.notify();
            });
        };
        Some(LinkedImages::new(hub, ReadFrom::Worktree { workspace, folder }, arrived))
    }

    fn headings(&self) -> Vec<usize> {
        let blocks = self.shown.as_ref().map(|shown| shown.blocks.iter());
        blocks.into_iter().flatten().enumerate().filter(|(_, (block, _))| block.heading).map(|(ix, _)| ix).collect()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn copied_whole(&self) -> String {
        self.selection.all_as_copied()
    }

    fn block(&self, ix: usize, cx: &App) -> AnyElement {
        let Some(shown) = &self.shown else { return div().into_any_element() };
        let Some((block, change)) = shown.blocks.get(ix) else { return div().into_any_element() };
        // One marked has no gap above or below it, which would be tinted, and its marks keep it apart.
        let flow = if unmarked(change) { block.flow } else { block.flow.map(|flow| flow.first(true).last(true)) };
        let written =
            Written::unfound(at(ix), element(&shown.name, ix), &block.source).block_of_a_text(flow, block.shown);
        let written = match change {
            Change::Table(marks) => written.marked(table_marked(marks, cx)),
            Change::Kept | Change::Removed | Change::Added => written,
        };
        let draws = match &shown.images {
            Some(images) => Draws::default().images(images, (), &[]),
            None => Draws::default(),
        };
        let text = self.texts.drawing(Of::Document(ix), || self.texts.draw(&self.selection, &written, draws));
        let kept_next = shown.blocks.get(ix + 1).is_some_and(|(_, next)| unmarked(next));
        let column = in_column(marked(text, change, kept_next, cx));
        let column = if ix == 0 { column.pt(look::Space::XLarge) } else { column };
        let last = ix + 1 == shown.blocks.len();
        if last { column.pb(look::Space::XLarge) } else { column }.into_any_element()
    }
}

impl Steps for Document {
    /// What was being brought into view gives way, as it does to the keys that scroll a page, rather than scroll back
    /// to it after.
    fn step(&mut self, way: Way, cx: &mut Context<Self>) {
        let top = self.list.logical_scroll_top();
        if let Some(heading) = stop_beside(self.headings(), top.item_ix, Within::scrolled(top.offset_in_item), way) {
            self.selection.reveal().done();
            self.list.scroll_to(ListOffset { item_ix: heading, offset_in_item: px(0.0) });
            cx.notify();
        }
    }

    fn select_step(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let Some((end, within)) = self.selection.far_end() else { return };
        let Of::Document(block) = end.of else { return };
        if let Some(heading) = stop_beside(self.headings(), block, within, way) {
            self.selection.move_to_start_of(at(heading), window, cx);
        }
    }
}

impl Render for Document {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let blocks = list(self.list.clone(), cx.processor(|this, ix, _, cx| this.block(ix, cx))).size_full();
        let selecting = Scrolled::new("document-frames", Blocks(self.list.clone()), &self.selection, blocks);
        with_step_keys(self.selection.with_keys(div().size_full().child(selecting)), cx)
    }
}

struct Blocks(ListState);

impl Scroller for Blocks {
    fn scroll_down(&self, by: Pixels) {
        self.0.scroll_by(by);
    }

    fn scrolled(&self) -> Pixels {
        -self.0.scroll_px_offset_for_scrollbar().y
    }

    fn to_start(&self) {
        self.0.scroll_to(ListOffset::default());
    }

    fn to_end(&self, _: Instant) {
        self.0.scroll_to_end();
    }

    fn show(&self, of: Of) -> bool {
        let Of::Document(block) = of else { return false };
        let out_of_view = |out: Option<bool>| out != Some(false);
        let shows =
            !out_of_view(self.0.item_is_above_viewport(block)) && !out_of_view(self.0.item_is_below_viewport(block));
        if !shows {
            self.0.scroll_to_reveal_item(block);
        }
        !shows
    }
}

/// Marks a block that was removed or added, with a paragraph's gap below if `kept_next`, a block that didn't change, is
/// after it. Others are drawn as they are.
fn marked(text: AnyElement, change: &Change, kept_next: bool, cx: &App) -> AnyElement {
    let mark = match change {
        Change::Kept | Change::Table(_) => return text,
        Change::Removed => Mark::Removed,
        Change::Added => Mark::Added,
    };
    let colors = look::colors(cx);
    let block = div()
        .w_full()
        .my(px(2.0))
        .pl(look::Space::Medium)
        .pr(look::Space::Small)
        .py(look::Space::XSmall)
        .border_l(look::QUOTE_RULE)
        .border_color(color(mark, colors))
        .rounded_r(px(4.0))
        .when(kept_next, |block| block.mb(look::Space::Medium));
    tinted(block, mark, colors).child(text).into_any_element()
}

fn tinted<E: Styled>(element: E, mark: Mark, colors: &look::Colors) -> E {
    let element = element.bg(look::Strength::Soft.of(color(mark, colors)));
    if mark == Mark::Removed { element.text_color(colors.text_muted).line_through() } else { element }
}

fn color(mark: Mark, colors: &look::Colors) -> Hsla {
    match mark {
        Mark::Removed => colors.removed,
        Mark::Added => colors.added,
    }
}

fn unmarked(change: &Change) -> bool {
    matches!(change, Change::Kept | Change::Table(_))
}

/// Every row has room for a bar, clear where there's none, so the columns stay lined up. A column has none, since the
/// room beside its cells, which the kit fills with their tint, has no edge to draw one on.
fn table_marked(marks: &Arc<TableMarks>, cx: &App) -> Marked {
    let colors = look::colors(cx);
    let behind = (marks.words.iter())
        .flat_map(|words| {
            let tint = look::Strength::Strong.of(color(words.mark, colors));
            words.ranges.iter().map(move |range| (words.leaf, range.clone(), tint))
        })
        .collect();
    let struck = HighlightStyle {
        color: Some(colors.text_muted),
        strikethrough: Some(StrikethroughStyle { thickness: px(1.0), color: None }),
        ..HighlightStyle::default()
    };
    let styles = (marks.words.iter().filter(|words| words.mark == Mark::Removed))
        .map(|words| (words.leaf, words.ranges.iter().map(|range| (range.clone(), struck)).collect()))
        .collect();
    let (row_marks, row_colors) = (marks.clone(), colors.clone());
    let rows = move |row: usize| {
        let mark = row_marks.rows.get(row).copied().flatten();
        let bar = mark.map_or(gpui_kit::transparent_black(), |mark| color(mark, &row_colors));
        let style = StyleRefinement::default().border_l(look::QUOTE_RULE).border_color(bar);
        Some(match mark {
            Some(mark) => tinted(style, mark, &row_colors),
            None => style,
        })
    };
    let (marks, colors) = (marks.clone(), colors.clone());
    let cells = move |at: TableCellAt| {
        if marks.rows.get(at.row).copied().flatten().is_some() {
            return None;
        }
        let mark = marks.columns.get(at.column).copied().flatten()?;
        Some(tinted(StyleRefinement::default(), mark, &colors))
    };
    Marked { rows: Arc::new(rows), cells: Arc::new(cells), styles, behind }
}

fn texts(focus: &FocusHandle, cx: &mut Context<Document>) -> (Texts, Selection) {
    let this = cx.weak_entity();
    // A long block is parsed on another thread, and drawn once it's in, at its own height.
    let texts = Texts::new(move |of, cx| {
        let _ = this.update(cx, |document, cx| {
            if let Of::Document(ix) = of {
                // Measured again, keeping where in it the list is scrolled to, as a splice wouldn't.
                document.list.remeasure_items(ix..ix + 1);
            }
            cx.notify();
        });
    });
    (texts.clone(), Selection::new(texts, focus.clone()))
}

fn at(ix: usize) -> TextAt {
    TextAt::first_of(Of::Document(ix))
}

fn element(name: &SharedString, ix: usize) -> ElementId {
    ElementId::NamedInteger(name.clone(), u64::try_from(ix).unwrap_or(u64::MAX))
}
