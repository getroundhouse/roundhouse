use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use client_transcript::{Document, FileLinks};
use client_ui::diff::{Comparison, Host, Opened, Versions};
use code_view::CodeView;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Task, Window, div,
};
use layout::Row;
use view::{DiffView, WholeFile};

use super::viewer::Shared;
use super::{layout, view};
use crate::file_comments::{Comments, LayoutChanged};
use crate::file_view::FilePreview;
use crate::image_diff::{ImageDiff, has_lines_too, shows_pictures};
use crate::patch::FilePatch;
use crate::review::{Diffed, Review, ReviewEvent};
use crate::shared_choice::{Chosen, OnASwitch as _, choose, chosen, switch_of};
use crate::{FlipImage, file_header, image_diff, long_lines};

#[derive(Clone, Debug)]
pub enum FileDiffEvent {
    /// Open the current file near the line being reviewed.
    File,
}

pub struct FileDiff {
    pub(super) review: Entity<Review>,
    pub(super) comments: Entity<Comments>,
    pub path: Option<SharedString>,
    pub(super) comparison: Comparison,
    pub image: Entity<ImageDiff>,
    pub(super) links: FileLinks,
    pub(super) rendered: Option<(Arc<Versions>, Entity<Document>)>,
    /// The lines opened in each file, by path, kept while other files show, until the file tab closes.
    pub(super) opened: HashMap<SharedString, Opened>,
    pub(super) rows: Arc<[Row]>,
    /// The lines, once they've been fed to it.
    pub(super) viewer: Option<Entity<CodeView>>,
    pub(super) between: Shared,
    /// Making the lines for the rows laid out last, off the main thread. Laying them out again drops it.
    pub(super) feeding: Option<Task<()>>,
    /// Whether the next lines are another file's, which starts at its top.
    pub(super) fresh: bool,
    /// Target in the current file, kept until its line appears or the base finishes loading.
    pub(super) near: Option<std::num::NonZeroU32>,
    /// Where keys go while the file tab shows neither lines nor a comment being written, so the window's keys reach
    /// the app.
    pub(super) focus: FocusHandle,
    pub(super) _subscriptions: [Subscription; 5],
}

impl EventEmitter<FileDiffEvent> for FileDiff {}

impl Focusable for FileDiff {
    /// The lines' while they show.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.viewer {
            Some(viewer) if self.shows_lines(cx) => viewer.focus_handle(cx),
            Some(_) | None => self.focus.clone(),
        }
    }
}

impl Host for FileDiff {
    fn comparison(&mut self) -> &mut Comparison {
        &mut self.comparison
    }
}

impl FileDiff {
    /// Whether the new side is the checkout, including while the selected comparison is loading.
    pub(crate) fn worktree(&self, cx: &App) -> bool {
        self.review.read(cx).comparison().and_then(|range| range.tip.as_ref()).is_none()
    }

    pub fn is_ready(&self) -> bool {
        self.comparison.is_ready() && self.feeding.is_none()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn has_read_the_base(&self) -> bool {
        self.comparison.has_read_the_base()
    }

    pub fn new(review: Entity<Review>, comments: Entity<Comments>, links: FileLinks, cx: &mut Context<Self>) -> Self {
        let loading = cx.subscribe(&review, |t, _, event: &ReviewEvent, cx| {
            if matches!(event, ReviewEvent::Loaded) {
                t.show(t.path.clone(), cx);
            }
        });
        // Every workspace's diff shows as the one chosen last.
        let choosing = cx.observe_global::<Chosen<DiffView>>(Self::lay_out_again);
        let unfolding = cx.observe_global::<Chosen<WholeFile>>(Self::lay_out_again);
        let previewing = cx.observe_global::<Chosen<FilePreview>>(Self::lay_out_again);
        let drafting = cx.subscribe(&comments, |t, _, _: &LayoutChanged, cx| t.lay_out_again(cx));
        let image = cx.new(|cx| ImageDiff::new(review.clone(), cx));
        Self {
            review,
            comments,
            path: None,
            comparison: Comparison::default(),
            image,
            links,
            rendered: None,
            opened: HashMap::new(),
            rows: Arc::from([]),
            viewer: None,
            between: Shared::default(),
            feeding: None,
            fresh: false,
            near: None,
            focus: cx.focus_handle(),
            _subscriptions: [loading, choosing, unfolding, previewing, drafting],
        }
    }

    pub fn show(&mut self, path: Option<SharedString>, cx: &mut Context<Self>) {
        // A new comparison clears the patch even when it keeps the same path. Drop all three
        // views of the previous patch before the replacement arrives.
        if self.path != path || self.file(cx).is_none() {
            self.path = path;
            self.near = None;
            self.feeding = None;
            self.rendered = None;
            self.rows = Arc::from([]);
            self.fresh = true;
            self.comparison.invalidate();
            self.image.update(cx, ImageDiff::clear);
        }
        if let Some(path) = &self.path {
            self.image.update(cx, |image, cx| image.read(path, cx));
        }
        self.comparison.show_file(&self.review, self.path.is_some(), cx);
        cx.notify();
    }

    /// Closes every unchanged stretch that was opened, as the file tab closes, so a file shown afresh shows only its
    /// changes.
    pub(crate) fn fold_all(&mut self, cx: &mut Context<Self>) {
        self.opened.clear();
        self.lay_out_again(cx);
    }

    /// `None` once it no longer changes anything.
    pub fn file<'a>(&self, cx: &'a App) -> Option<&'a FilePatch> {
        self.path.as_ref().and(self.review.read(cx).file())
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn shows_line(&self, new: u32) -> Option<SharedString> {
        let shows = self
            .rows
            .iter()
            .any(|row| matches!(row, Row::Line { new: Some(n), .. } | Row::Pair { new: Some(n), .. } if *n == new));
        self.comparison.shown.as_ref()?.new_line(new).filter(|_| shows)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn says_instead(&self, cx: &App) -> Option<&'static str> {
        self.drawn(cx).err()
    }

    fn drawn(&self, cx: &App) -> Result<FilePatch, &'static str> {
        let diffed = self.path.as_ref().map_or(Diffed::Loading, |_| self.review.read(cx).diffed());
        let file = diffed.patch()?;
        if shows_pictures(file, cx) || self.comparison.shown.is_some() {
            Ok(file.clone())
        } else {
            Err(Diffed::LOADING)
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn shown_as(&self, cx: &App) -> DiffView {
        chosen::<DiffView>(cx)
    }

    /// Whether its lines show, rather than pictures, its file rendered, or that there's nothing to show.
    pub fn shows_lines(&self, cx: &App) -> bool {
        let lines = self.drawn(cx).is_ok_and(|file| !shows_pictures(&file, cx));
        let ready = self.viewer.is_some() && !self.fresh;
        lines && ready && self.view(cx) != DiffView::Rendered && !self.rows.is_empty()
    }

    pub(super) fn view(&self, cx: &App) -> DiffView {
        chosen::<DiffView>(cx).of(self.path.as_deref().unwrap_or_default())
    }

    fn file_mode(&self, file: &FilePatch, cx: &Context<Self>) -> Option<AnyElement> {
        if file.new_path().is_none() {
            return Some(div().text_color(look::colors(cx).text_muted).child("Deleted").into_any_element());
        }
        if !self.worktree(cx) {
            return None;
        }
        let diff = cx.weak_entity();
        let mode = file_header::mode(false, move |cx| {
            let _ = diff.update(cx, |t, cx| {
                if t.worktree(cx) {
                    cx.emit(FileDiffEvent::File);
                }
            });
        });
        Some(mode.into_any_element())
    }

    /// The switch keeps its place beside File and Diff, so the button that comes and goes is before it.
    fn view_controls(&self, file: &FilePatch, cx: &App) -> gpui_kit::Div {
        let view = self.view(cx);
        let mut views = switch_of(DiffView::for_file(file.path()), view);
        if has_lines_too(file) {
            let preview = FilePreview::Preview;
            views = views.icon(preview.id(), preview.icon(), preview.name(), false, move |_, cx| choose(preview, cx));
        }
        let folds = file.new_path().is_some() && view != DiffView::Rendered;
        file_header::tools().children(folds.then(|| unchanged_lines(cx))).child(views)
    }

    pub(super) fn open(&mut self, lines: Range<u32>, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else { return };
        let commit = self.review.read(cx).base_commit().cloned();
        self.opened.entry(path).or_default().open(commit.as_ref(), lines);
        self.lay_out_again(cx);
    }

    pub(super) fn lay_out_again(&mut self, cx: &mut Context<Self>) {
        self.comparison.invalidate();
        cx.notify();
    }
}

/// The button that shows all the unchanged lines, or folds them again.
fn unchanged_lines(cx: &App) -> look::Button {
    let whole = chosen::<WholeFile>(cx).0;
    let (icon, tooltip) = if whole {
        (Lucide::FoldVertical, "Collapse unchanged lines")
    } else {
        (Lucide::ChevronsUpDown, "Show all unchanged lines")
    };
    look::icon_button("diff-whole-file", look::ButtonKind::Borderless, look::ControlSize::Regular, icon)
        .on(whole)
        .tooltip(tooltip)
        .on_click(move |_, _, cx| choose(WholeFile(!whole), cx))
}

impl Render for FileDiff {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shows = self.drawn(cx);
        let pictured = shows.as_ref().is_ok_and(|file| shows_pictures(file, cx));
        let showing = self.worktree(cx) && self.shows_lines(cx);
        self.comments.update(cx, |comments, cx| {
            let source = self.path.as_ref().zip(self.viewer.as_ref()).filter(|_| showing);
            comments.show(source, Some(self.between.borrow().at.clone()), &self.focus, window, cx);
        });
        let lines_gone = !self.shows_lines(cx)
            && self.viewer.as_ref().is_some_and(|viewer| viewer.read(cx).has_the_keyboard(window, cx));
        if lines_gone {
            window.focus(&self.focus_handle(cx), cx);
        }
        let content = match shows {
            Ok(file) => {
                let renamed = file.old_path().filter(|old| *old != file.path()).map(|old| format!("from {old}"));
                let mode = self.file_mode(&file, cx);
                let rendered = self.view(cx) == DiffView::Rendered;
                let (views, body) = if pictured {
                    let choices = ImageDiff::choices(&self.image, cx).map(IntoElement::into_any_element);
                    (choices, self.image.clone().into_any_element())
                } else {
                    let body = if rendered { self.rendered_file(cx) } else { self.lines(window, cx) };
                    (Some(self.view_controls(&file, cx).into_any_element()), body)
                };
                let options = (!pictured).then(|| long_lines::menu(!rendered, window));
                let tools = file_header::tools().children(views).children(mode).children(options);
                v_flex()
                    .size_full()
                    .child(file_header::header(
                        file_header::Named { path: file.path(), ignored: false, renamed, machine: None },
                        None,
                        Some(tools),
                        window,
                        cx,
                    ))
                    .child(div().flex_1().min_h_0().child(body))
                    .into_any_element()
            }
            Err(said) => look::nothing_to_show(said).into_any_element(),
        };
        // Space flips a changed image, while it's flipped between its two sides. Only while it shows images, with no
        // lines to comment on, since the binding would take Space from what a comment is typed in.
        div()
            .track_focus(&self.focus)
            .when(pictured, |root| {
                root.key_context(image_diff::KEY_CONTEXT)
                    .on_action(cx.listener(|t, _: &FlipImage, _, cx| t.image.update(cx, ImageDiff::flip)))
            })
            .size_full()
            .child(content)
    }
}
