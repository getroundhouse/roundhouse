use std::collections::HashMap;
use std::rc::Rc;

use client_ui::diff::feed::{CommentLine, key_of};
use client_ui::diff::layout::{Band, Note};
use code_view::CodeView;
use gpui_kit::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable as _, InteractiveElement as _, ParentElement as _,
    SharedString, Subscription, Window, div,
};
use protocol::model::CommentDraft;

use super::Draft;
use super::control::add_button;
use super::gesture::Drag;
use crate::review::Review;

#[derive(Clone, Debug)]
pub enum CommentsEvent {
    AddToChat(String),
    Writing { at_once: bool },
    Save(u64, CommentDraft),
    Recovery { away: bool },
    Error(String),
}

/// A box moved, opened or closed. Typing only needs a new measurement.
pub(crate) struct LayoutChanged;

impl EventEmitter<CommentsEvent> for Comments {}
impl EventEmitter<LayoutChanged> for Comments {}

/// The plain file's rows are already its line numbers. Only a diff needs a map.
pub(super) struct Shown {
    pub(super) path: SharedString,
    pub(super) viewer: Entity<CodeView>,
    pub(super) columns: Option<Rc<[Vec<CommentLine>]>>,
}

impl Shown {
    pub(super) fn connects_to_next(&self, column: usize, row: usize) -> bool {
        self.columns
            .as_ref()
            .and_then(|s| s.get(column)?.get(row + 1))
            .is_some_and(|next| next.before == client_ui::diff::feed::Before::Line)
    }

    pub(super) fn line(&self, column: usize, row: usize) -> Option<CommentLine> {
        match &self.columns {
            Some(columns) => columns.get(column)?.get(row).copied(),
            None => Some(CommentLine { new: Some(u32::try_from(row + 1).ok()?), ..CommentLine::default() }),
        }
    }
}

pub struct Comments {
    pub(super) review: Entity<Review>,
    pub(crate) links: client_ui::references::Links<()>,
    pub(crate) reveal: bool,
    pub(crate) attempt: u64,
    pub(super) blocked: Option<super::saving::Blocked>,
    pub draft: Option<Draft>,
    pub(super) shown: Option<Shown>,
    pub(super) file_bands: HashMap<u64, Band>,
    pub(super) drag: Option<Drag>,
    pub(super) in_sight: bool,
    pub(super) focus: FocusHandle,
    _watching: [Subscription; 2],
}

impl Comments {
    pub(crate) fn new(review: Entity<Review>, cx: &mut Context<Self>) -> Self {
        let drafting = cx.observe_self(|t, cx| {
            if let Some(shown) = &t.shown
                && t.draft.is_some()
            {
                shown.viewer.update(cx, |viewer, cx| viewer.measure_again(key_of(&Band::Draft), cx));
            }
        });
        let saved = cx.observe(&review, |t, _, cx| {
            if let Some(shown) = &t.shown {
                let notes = t.notes(&shown.path, cx);
                shown.viewer.update(cx, |viewer, cx| {
                    for note in notes {
                        viewer.measure_again(key_of(&note.row), cx);
                    }
                });
            }
            cx.emit(LayoutChanged);
        });
        Self {
            review,
            links: client_ui::references::Links::for_editor(cx),
            reveal: false,
            attempt: 0,
            blocked: None,
            draft: None,
            shown: None,
            file_bands: HashMap::new(),
            drag: None,
            in_sight: false,
            focus: cx.focus_handle(),
            _watching: [drafting, saved],
        }
    }

    pub(super) fn relayout(cx: &mut Context<Self>) {
        cx.emit(LayoutChanged);
        cx.notify();
    }

    pub(crate) fn install(comments: &Entity<Self>, lines: &mut CodeView, cx: &mut Context<CodeView>) {
        let view = comments.downgrade();
        lines.control_lines_with(
            Rc::new(move |side, line, shown, window, cx| add_button((side, line), shown, view.clone(), window, cx)),
            cx,
        );
    }

    /// The two views take turns showing the same draft. A hidden editor must never keep dictation or a drag.
    pub(crate) fn show(
        &mut self,
        source: Option<(&SharedString, &Entity<CodeView>)>,
        columns: Option<Rc<[Vec<CommentLine>]>>,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.links.drawing(cx);
        let next = source.map(|(path, viewer)| Shown { path: path.clone(), viewer: viewer.clone(), columns });
        let same = self.shown.as_ref().zip(next.as_ref()).is_some_and(|(a, b)| {
            a.path == b.path && a.viewer == b.viewer && (self.drag.is_none() || a.columns == b.columns)
        });
        if !same {
            self.drag = None;
            self.blocked = None;
        }
        self.shown = next;
        if self.shown.as_ref().is_some_and(|s| s.columns.is_some()) {
            self.reveal_comment(cx);
        }
        if !same {
            self.update_dictation(cx);
        }
        if let Some(draft) = &self.draft
            && draft.editor.input.focus_handle(cx).is_focused(window)
            && !self.shows(&draft.position)
        {
            window.focus(focus, cx);
        }
    }

    pub(super) fn reveal_comment(&mut self, cx: &mut Context<Self>) {
        if self.reveal
            && let Some(shown) = &self.shown
            && let Some(row) = shown.viewer.read(cx).annotation_line(key_of(&Band::Draft))
        {
            self.reveal = false;
            shown.viewer.update(cx, |viewer, cx| viewer.scroll_to_row(row.saturating_sub(4), cx));
            cx.emit(CommentsEvent::Recovery { away: false });
        }
    }

    pub(crate) fn wrap(comments: &Entity<Self>, cx: &mut App) -> gpui_kit::Div {
        comments.update(cx, |this, cx| {
            div()
                .track_focus(&this.focus)
                .capture_key_down(cx.listener(Self::cancel_drag))
                .child(Self::observe_drag(cx))
        })
    }

    /// One being edited shows only as it's being written.
    pub(crate) fn notes(&self, path: &SharedString, cx: &App) -> Vec<Note> {
        let editing = self.draft.as_ref().and_then(|draft| draft.editing.as_ref());
        let comments =
            self.review.read(cx).comments.iter().filter(|c| c.path == path.as_ref() && editing != Some(&c.id));
        let mut notes: Vec<Note> = comments
            .map(|c| Note { side: c.side, line: c.line, range: c.range, row: Band::Comment(c.id.clone()) })
            .collect();
        if let Some(draft) = self.draft.as_ref().filter(|draft| &draft.position.path == path) {
            notes.push(Note {
                side: draft.position.side,
                line: draft.position.line,
                range: draft.position.range,
                row: Band::Draft,
            });
        }
        notes
    }
}
