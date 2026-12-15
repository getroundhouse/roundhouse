use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use code_view::CodeView;
use draft::Draft;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement, Render, SharedString, Styled, Subscription, Task, Window, div,
};
use layout::{Band, Row};
use opened::Opened;
use protocol::model::CommentDraft;
use shown::{Making, Shown};
use sides::Versions;
use transcript::Document;
use view::DiffView;

use super::viewer::Shared;
use super::{draft, layout, opened, shown, sides, view};
use crate::file_header::file_header;
use crate::file_view::FilePreview;
use crate::image_diff::{ImageDiff, has_lines_too, shows_pictures};
use crate::patch::FilePatch;
use crate::review::{Diffed, Review, ReviewEvent};
use crate::shared_choice::{Chosen, OnASwitch as _, choose, chosen, switch_of};
use crate::{FlipImage, image_diff};

#[derive(Clone, Debug)]
pub enum FileDiffEvent {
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
    pub(super) shown: Option<Shown>,
    /// Kept while another file shows, and shows again with its file.
    pub draft: Option<Draft>,
    pub(super) in_sight: bool,
    pub image: Entity<ImageDiff>,
    pub(super) document: Entity<Document>,
    pub(super) rendered: Option<Arc<Versions>>,
    /// The lines opened in each file, by path, kept while other files show, until the file tab closes.
    pub(super) opened: HashMap<SharedString, Opened>,
    pub(super) rows: Arc<[Row]>,
    pub(super) stale: bool,
    pub(super) making: Making,
    /// The lines, once they've been fed to it.
    pub(super) viewer: Option<Entity<CodeView>>,
    pub(super) between: Shared,
    /// Making the lines for the rows laid out last, off the main thread. Laying them out again drops it.
    pub(super) feeding: Option<Task<()>>,
    /// Whether the next lines are another file's, which starts at its top.
    pub(super) fresh: bool,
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

impl FileDiff {
    pub fn new(review: Entity<Review>, links: transcript::FileLinks, cx: &mut Context<Self>) -> Self {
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
            shown: None,
            draft: None,
            in_sight: false,
            image,
            document: cx.new(|cx| Document::new(cx).with_file_links(links)),
            rendered: None,
            opened: HashMap::new(),
            rows: Arc::from([]),
            stale: true,
            making: Making::default(),
            viewer: None,
            between: Shared::default(),
            feeding: None,
            fresh: false,
            focus: cx.focus_handle(),
            _subscriptions: [observing, loading, choosing, previewing, drafting],
        }
    }

    pub fn show(&mut self, path: Option<SharedString>, cx: &mut Context<Self>) {
        if self.path != path {
            self.path = path;
            self.rows = Arc::from([]);
            self.fresh = true;
            self.stale = true;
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
        let line = self.shown.as_ref()?.sides.new.line(new).filter(|_| shows)?;
        Some(line.text.clone())
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn says_instead(&self, cx: &App) -> Option<&'static str> {
        self.drawn(cx).err()
    }

    fn drawn(&self, cx: &App) -> Result<FilePatch, &'static str> {
        let diffed = self.path.as_ref().map_or(Diffed::Loading, |_| self.review.read(cx).diffed());
        match diffed {
            Diffed::Patch(file) if shows_pictures(file, cx) || self.shown.is_some() => Ok(file.clone()),
            Diffed::Patch(_) | Diffed::Loading => Err("Loading…"),
            Diffed::Unchanged => Err("This file has no changes now"),
            Diffed::Failed => Err("Couldn't read this file's changes"),
            Diffed::NameNotUtf8 => Err("This file's name isn't valid UTF-8, so its changes can't be shown"),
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

    pub(super) fn open(&mut self, lines: Range<u32>, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else { return };
        let commit = self.review.read(cx).base_commit().cloned();
        self.opened.entry(path).or_default().open(commit.as_ref(), lines);
        self.lay_out_again(cx);
    }

    pub(super) fn lay_out_again(&mut self, cx: &mut Context<Self>) {
        self.stale = true;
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
                && (pictured || self.shown.as_ref().is_none_or(|shown| shown.file.path() != &draft.position.path))
        });
        let lines_gone = !self.shows_lines(cx)
            && self.viewer.as_ref().is_some_and(|viewer| viewer.read(cx).has_the_keyboard(window, cx));
        if draft_gone || lines_gone {
            window.focus(&self.focus_handle(cx), cx);
        }
        let content = match shows {
            Ok(_) if pictured => self.image.clone().into_any_element(),
            Ok(file) => {
                let renamed = file.old_path().filter(|old| *old != file.path()).map(|old| format!("from {old}"));
                let view = self.view(cx);
                let mut choices = switch_of(DiffView::for_file(file.path()), view);
                // An SVG's lines show while the file tab's Source is chosen, and its Preview shows its pictures.
                if has_lines_too(&file) {
                    let preview = FilePreview::Preview;
                    choices = choices.icon(preview.id(), preview.icon(), preview.name(), false, move |_, cx| {
                        choose(preview, cx);
                    });
                }
                let choices = choices.into_any_element();
                let rendered = view == DiffView::Rendered;
                let body = if rendered { self.rendered_file(cx) } else { self.lines(window, cx) };
                let options = (!rendered).then(crate::long_lines::menu);
                v_flex()
                    .size_full()
                    .child(file_header(file.path(), renamed, [choices].into_iter().chain(options), window, cx))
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
