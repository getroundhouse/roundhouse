use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use client_transcript::Document;
use client_ui::diff::{Comparison, Host, Opened, Versions};
use code_view::CodeView;
use draft::Draft;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement, Render, SharedString, Styled, Subscription, Task, Window, div,
};
use layout::{Band, Row};
use protocol::model::CommentDraft;
use view::{DiffView, WholeFile};

use super::viewer::Shared;
use super::{draft, layout, view};
use crate::file_header::{self, Unchanged};
use crate::file_view::FilePreview;
use crate::image_diff::{ImageDiff, has_lines_too, shows_pictures};
use crate::patch::FilePatch;
use crate::review::{Diffed, Review, ReviewEvent};
use crate::shared_choice::{Chosen, OnASwitch as _, choose, chosen};
use crate::{FlipImage, image_diff};

#[derive(Clone, Debug)]
pub enum FileDiffEvent {
    /// Open the current file near the line being reviewed.
    File,
    /// Put this in the chat's composer.
    AddToChat(String),
    /// A comment is being written, so the hub can keep it: within a moment while it's typed, or at once as it's
    /// started or cancelled.
    Writing {
        at_once: bool,
    },
    /// Save this, the comment that was being written, whose box has gone.
    Save(CommentDraft),
    Error(String),
}

pub struct FileDiff {
    pub(super) review: Entity<Review>,
    pub(crate) links: client_ui::references::Links<()>,
    pub path: Option<SharedString>,
    pub(super) comparison: Comparison,
    /// Kept while another file shows, and shows again with its file.
    pub draft: Option<Draft>,
    pub(super) in_sight: bool,
    pub image: Entity<ImageDiff>,
    pub(super) document: Entity<Document>,
    pub(super) rendered: Option<Arc<Versions>>,
    /// The lines opened in each file, by path, kept while other files show, until the file tab closes.
    pub(super) opened: HashMap<SharedString, Opened>,
    pub(super) rows: Arc<[Row]>,
    /// The lines, once they've been fed to it.
    pub(super) viewer: Option<Entity<CodeView>>,
    pub(super) between: Shared,
    pub(super) drag: Option<super::gesture::Drag>,
    /// Making the lines for the rows laid out last, off the main thread. Laying them out again drops it.
    pub(super) feeding: Option<Task<()>>,
    /// Whether the next lines are another file's, which starts at its top.
    pub(super) fresh: bool,
    /// Target in the current file, kept until its line appears or the base finishes loading.
    pub(super) near: Option<std::num::NonZeroU32>,
    /// Where keys go while the file tab shows neither lines nor a comment being written, so the window's keys reach
    /// the app.
    pub(super) focus: FocusHandle,
    pub(super) _subscriptions: [Subscription; 6],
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
    fn show_file(&mut self, cx: &mut Context<Self>) {
        self.set_in_sight(self.in_sight, cx);
        self.comparison.show_file(&self.review, self.path.is_some(), cx);
    }

    pub fn is_ready(&self) -> bool {
        self.comparison.is_ready() && self.feeding.is_none()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn has_read_the_base(&self) -> bool {
        self.comparison.has_read_the_base()
    }

    pub fn new(review: Entity<Review>, links: client_transcript::FileLinks, cx: &mut Context<Self>) -> Self {
        // Comments show as they come and go, and the file again once the diff has loaded again.
        let observing = cx.observe(&review, |t, _, cx| {
            t.measure_comments_again(cx);
            t.lay_out_again(cx);
        });
        let loading = cx.subscribe(&review, |t, _, event: &ReviewEvent, cx| {
            if matches!(event, ReviewEvent::Loaded) {
                t.show_file(cx);
            }
        });
        // Every workspace's diff shows as the one chosen last.
        let choosing = cx.observe_global::<Chosen<DiffView>>(Self::lay_out_again);
        let unfolding = cx.observe_global::<Chosen<WholeFile>>(Self::lay_out_again);
        let previewing = cx.observe_global::<Chosen<FilePreview>>(Self::lay_out_again);
        // What a comment's box shows is the diff's: its words, the words being dictated into it and the controls in
        // place of its buttons. Each change to them says the diff changed, so the box is measured again then, however
        // it changed.
        let drafting = cx.observe_self(|t, cx| {
            if t.draft.is_some() {
                t.measure_again(&Band::Draft, cx);
            }
        });
        let image = cx.new(|cx| ImageDiff::new(review.clone(), cx));
        Self {
            review,
            links: client_ui::references::Links::for_editor(cx),
            path: None,
            comparison: Comparison::default(),
            draft: None,
            in_sight: false,
            image,
            document: cx.new(|cx| Document::new(cx).with_file_links(links)),
            rendered: None,
            opened: HashMap::new(),
            rows: Arc::from([]),
            viewer: None,
            between: Shared::default(),
            feeding: None,
            fresh: false,
            drag: None,
            near: None,
            focus: cx.focus_handle(),
            _subscriptions: [observing, loading, choosing, unfolding, previewing, drafting],
        }
    }

    pub fn show(&mut self, path: Option<SharedString>, cx: &mut Context<Self>) {
        if self.path != path {
            self.drag = None;
            self.path = path;
            self.near = None;
            self.rows = Arc::from([]);
            self.fresh = true;
            self.comparison.invalidate();
            self.image.update(cx, |image, cx| image.show(self.path.clone(), cx));
            self.show_file(cx);
        }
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

    fn layout_controls(&self, file: &FilePatch, window: &Window, cx: &App) -> gpui_kit::Div {
        let view = self.view(cx);
        let mut choices = look::switch(look::SwitchKind::Trackless);
        for &choice in DiffView::for_file(file.path()) {
            choices = choices
                .icon(choice.id(), choice.icon(), choice.name(), choice == view, move |_, cx| choose(choice, cx));
        }
        if has_lines_too(file) {
            let preview = FilePreview::Preview;
            choices =
                choices.icon(preview.id(), preview.icon(), preview.name(), false, move |_, cx| choose(preview, cx));
        }
        if file.new_path().is_none() {
            return file_header::tools().child(choices);
        }
        let whole = chosen::<WholeFile>(cx).0;
        let state = if view == DiffView::Rendered {
            Unchanged::Rendered
        } else if whole {
            Unchanged::All
        } else {
            Unchanged::Folded
        };
        state.beside(choices, move |cx| choose(WholeFile(!whole), cx), window, cx)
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

impl Render for FileDiff {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.links.drawing(cx);
        let shows = self.drawn(cx);
        let pictured = shows.as_ref().is_ok_and(|file| shows_pictures(file, cx));
        // A retained draft can disappear on refresh, or as an SVG shows as pictures, and the lines as the file shows
        // pictures, renders or says why it can't show. Keeping focus on what isn't drawn would lose every shortcut,
        // including the Space release that ends a held dictation key, so the visible file takes focus instead.
        let draft_gone = self.draft.as_ref().is_some_and(|draft| {
            draft.editor.input.focus_handle(cx).is_focused(window)
                && (pictured
                    || self.comparison.shown.as_ref().is_none_or(|shown| shown.file.path() != &draft.position.path))
        });
        let lines_gone = !self.shows_lines(cx)
            && self.viewer.as_ref().is_some_and(|viewer| viewer.read(cx).has_the_keyboard(window, cx));
        if draft_gone || lines_gone {
            window.focus(&self.focus_handle(cx), cx);
        }
        let content = match shows {
            Ok(file) => {
                let renamed = file.old_path().filter(|old| *old != file.path()).map(|old| format!("from {old}"));
                let deleted = file.new_path().is_none();
                let tools = if deleted {
                    file_header::tools().child(div().text_color(look::colors(cx).text_muted).child("Deleted"))
                } else {
                    let diff = cx.weak_entity();
                    file_header::tools().child(file_header::mode(false, move |cx| {
                        let _ = diff.update(cx, |_, cx| cx.emit(FileDiffEvent::File));
                    }))
                };
                let (layout, tools, body) = if pictured {
                    let choices = ImageDiff::choices(&self.image, cx);
                    (None, file_header::tools().children(choices).child(tools), self.image.clone().into_any_element())
                } else {
                    let layout = self.layout_controls(&file, window, cx);
                    if self.view(cx) == DiffView::Rendered {
                        let room = div().w(look::ControlSize::Regular.height(window));
                        (Some(layout), tools.child(room), self.rendered_file(cx))
                    } else {
                        (Some(layout), tools.child(crate::long_lines::menu()), self.lines(window, cx))
                    }
                };
                v_flex()
                    .size_full()
                    .child(file_header::header(
                        file_header::Named { path: file.path(), ignored: false, renamed, machine: None },
                        layout,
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
