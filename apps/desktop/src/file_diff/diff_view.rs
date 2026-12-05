use super::{draft, draw, layout, list, opened, selection, shown, sides, view};
use crate::file_header::file_header;
use crate::file_view::FilePreview;
use crate::image_diff::{ImageDiff, has_lines_too, shows_pictures};
use crate::patch::FilePatch;
use crate::review::{Diffed, Review, ReviewEvent};
use crate::shared_choice::{Chosen, OnASwitch as _, choose, chosen, switch_of};
use crate::{FlipImage, image_diff};
use draft::Draft;
use draw::{Drawing, FOLD, SIGN, gutter};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext, Context, DispatchPhase, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Render,
    SharedString, Styled, Subscription, Window, canvas, div, font, px,
};
use layout::{Note, Old, Row, Shape};
use list::{Code, DiffList, Height, Place};
use opened::Opened;
use protocol::model::CommentDraft;
use selection::{DrawnLines, KEY_CONTEXT, Selection};
use shown::{Making, Shown};
use sides::{Extent, Versions};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use transcript::Document;
use view::DiffView;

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
    pub path: Option<SharedString>,
    pub(super) shown: Option<Shown>,
    /// Kept while another file shows, and shows again with its file.
    pub draft: Option<Draft>,
    pub(super) dictation_enabled: bool,
    pub image: Entity<ImageDiff>,
    pub(super) document: Entity<Document>,
    pub(super) rendered: Option<Arc<Versions>>,
    /// The lines opened in each file, by path, kept while other files show, until the file tab closes.
    pub(super) opened: HashMap<SharedString, Opened>,
    pub(super) list: DiffList,
    pub(super) rows: Rc<[Row]>,
    pub(super) stale: bool,
    pub(super) making: Making,
    pub(super) selection: Option<Selection>,
    pub(super) selecting: bool,
    pub(super) drawn: DrawnLines,
    /// Where keys go while the file tab shows, when no comment is being written, so the window's keys reach the app.
    pub(super) focus: FocusHandle,
    pub(super) _subscriptions: [Subscription; 4],
}

impl EventEmitter<FileDiffEvent> for FileDiff {}

impl Focusable for FileDiff {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FileDiff {
    pub fn new(review: Entity<Review>, cx: &mut Context<Self>) -> Self {
        // Comments show as they come and go, and the file again once the diff has loaded again.
        let observing = cx.observe(&review, |t, _, cx| t.lay_out_again(cx));
        let loading = cx.subscribe(&review, |t, _, event: &ReviewEvent, cx| {
            if matches!(event, ReviewEvent::Loaded) {
                t.show_file(cx);
            }
        });
        // Every workspace's diff shows as the one chosen last.
        let choosing = cx.observe_global::<Chosen<DiffView>>(Self::lay_out_again);
        let previewing = cx.observe_global::<Chosen<FilePreview>>(Self::lay_out_again);
        let image = cx.new(|cx| ImageDiff::new(review.clone(), cx));
        Self {
            review,
            path: None,
            shown: None,
            draft: None,
            dictation_enabled: false,
            image,
            document: cx.new(Document::new),
            rendered: None,
            opened: HashMap::new(),
            list: DiffList::new(cx),
            rows: Rc::from([]),
            stale: true,
            making: Making::default(),
            selection: None,
            selecting: false,
            drawn: DrawnLines::default(),
            focus: cx.focus_handle(),
            _subscriptions: [observing, loading, choosing, previewing],
        }
    }

    pub fn show(&mut self, path: Option<SharedString>, cx: &mut Context<Self>) {
        if self.path != path {
            self.path = path;
            self.rows = Rc::from([]);
            self.selection = None;
            self.list.go_to_start();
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
    pub fn scrolled_across(&self) -> gpui_kit::Pixels {
        self.list.across()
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

    /// Keeping the row at the top where it is.
    pub(super) fn rows(&mut self, cx: &mut Context<Self>) -> Rc<[Row]> {
        if !std::mem::take(&mut self.stale) {
            return self.rows.clone();
        }
        let Some(shown) = &self.shown else { return Rc::from([]) };
        let (view, notes, commit) = (self.view(cx), self.notes(cx), self.review.read(cx).base_commit().cloned());
        let none = Opened::default();
        let opened = self.path.as_ref().and_then(|path| self.opened.get(path)).unwrap_or(&none);
        let known = shown.sides.known().unwrap_or_default();
        let old = match shown.sides.extent {
            Extent::Hunks => Old::Hunks,
            Extent::Whole(lines) => Old::Whole(lines),
            Extent::InPart(lines) => Old::InPart { lines, known: &known },
        };
        let shape = Shape {
            file: &shown.file,
            old,
            opened,
            commit: commit.as_ref(),
            split: view.split(),
            everything: view.everything(),
            notes: &notes,
        };
        let laid = layout::rows(&shape);
        let rows: Rc<[Row]> = laid.rows.into();
        let top = self.list.top();
        let place = layout::same_row(&self.rows, &rows, top.row)
            .map_or_else(Place::default, |row| Place { row, offset: top.offset });
        self.list.set_rows(rows.iter().map(height).collect(), place);
        let was = std::mem::replace(&mut self.rows, rows.clone());
        self.keep_selection(&was, &rows);
        self.read_lines(&laid.missing);
        rows
    }

    /// One being edited shows only as it's being written.
    pub(super) fn notes(&self, cx: &App) -> Vec<Note> {
        let Some(path) = self.path.as_ref() else { return Vec::new() };
        let editing = self.draft.as_ref().and_then(|draft| draft.editing.as_ref());
        let comments =
            self.review.read(cx).comments.iter().filter(|c| c.path == path.as_ref() && editing != Some(&c.id));
        let mut notes: Vec<Note> =
            comments.map(|c| Note { side: c.side, line: c.line, row: Row::Comment(c.id.clone()) }).collect();
        if let Some(draft) = self.draft.as_ref().filter(|draft| &draft.position.path == path) {
            notes.push(Note { side: draft.position.side, line: draft.position.line, row: Row::Draft });
        }
        notes
    }

    pub(super) fn lines(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.rows(cx);
        self.drawn.borrow_mut().clear();
        let Some(shown) = &self.shown else { return div().into_any_element() };
        if rows.is_empty() {
            return look::nothing_to_show("Nothing in this file's lines changed").into_any_element();
        }
        let (mono, size) = (look::Type::Code.family(cx), look::Type::Code.size(window.rem_size()));
        let split = self.view(cx).split();
        let highest = usize::try_from(highest(&shown.file, shown.sides.extent.lines())).unwrap_or(usize::MAX);
        let (numbers, gutter) = gutter(highest, split);
        let advance = window.text_system().advance(window.text_system().resolve_font(&font(mono)), size, 'm');
        let widest = advance.map_or(px(0.), |advance| advance.width) * count(shown.sides.widest) + SIGN;
        self.list.set_code(Code { widest, columns: if split { 2 } else { 1 }, gutter: gutter + SIGN });
        let review = self.review.read(cx);
        let drawing = Drawing {
            sides: shown.sides.clone(),
            path: self.path.clone().unwrap_or_default(),
            numbers,
            gutter,
            marked: self.draft.as_ref().map(|draft| (draft.position.side, draft.position.line)),
            comments: review.comments.clone(),
            draft: self
                .draft
                .as_ref()
                .map(|draft| (draft.input.clone(), draft.dictation.clone(), draft.editing.is_some())),
            across: self.list.across(),
            selection: self.selection,
            drawn: self.drawn.clone(),
            view: cx.weak_entity(),
        };
        let list = self.list.render("diff-lines", move |ix, _, cx| match rows.get(ix) {
            Some(row) => draw::row(ix, row, &drawing, cx),
            None => div().into_any_element(),
        });
        div()
            .relative()
            .size_full()
            .line_height(look::CodeLines::File.height())
            .on_mouse_down(MouseButton::Left, cx.listener(Self::select_from))
            .child(list)
            .child(Self::follow_the_pointer(cx))
            .into_any_element()
    }

    pub(super) fn follow_the_pointer(cx: &Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        let painted = move |_, (), window: &mut Window, _: &mut App| {
            let (moving, lifting) = (view.clone(), view.clone());
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && event.pressed_button == Some(MouseButton::Left) {
                    let _ = moving.update(cx, |t, cx| t.select_to(event.position, cx));
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    let _ = lifting.update(cx, |t, _| t.stop_selecting());
                }
            });
        };
        div().absolute().size_0().child(canvas(|_, _, _| (), painted)).into_any_element()
    }
}

fn height(row: &Row) -> Height {
    match row {
        Row::Line { .. } | Row::Pair { .. } => Height::Fixed(look::CodeLines::File.height()),
        Row::Fold(_) => Height::Fixed(FOLD.height()),
        Row::Comment(id) => Height::Measured(format!("comment-{id}").into()),
        Row::Draft => Height::Measured("draft".into()),
    }
}

fn highest(file: &FilePatch, whole: Option<u32>) -> u32 {
    let last = file.hunks().last().map_or((1, 1), |hunk| (hunk.old_end(), hunk.new_end()));
    let after = whole.map_or(0, |length| length.saturating_add(1).saturating_sub(last.0));
    last.0.max(last.1) + after
}

#[expect(clippy::cast_precision_loss, reason = "a line has far fewer characters than a float counts exactly")]
fn count(characters: usize) -> f32 {
    characters as f32
}

impl Render for FileDiff {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shows = self.drawn(cx);
        let pictured = shows.as_ref().is_ok_and(|file| shows_pictures(file, cx));
        // A retained draft can disappear on refresh, or as an SVG shows as pictures. Keeping focus on its undrawn input
        // would lose every shortcut, including the Space release that ends a held dictation key, so the visible file
        // takes focus instead.
        if let Some(draft) = &self.draft
            && draft.input.focus_handle(cx).is_focused(window)
            && (pictured || self.shown.as_ref().is_none_or(|shown| shown.file.path() != &draft.position.path))
        {
            window.focus(&self.focus, cx);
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
                let body = if view == DiffView::Rendered { self.rendered_file(cx) } else { self.lines(window, cx) };
                v_flex()
                    .size_full()
                    .child(file_header(file.path(), renamed, Some(choices), cx))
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
            .when(!pictured, |root| {
                root.key_context(KEY_CONTEXT)
                    .on_action(cx.listener(Self::copy))
                    .on_action(cx.listener(Self::select_all))
            })
            .size_full()
            .child(content)
    }
}
