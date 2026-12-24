//! The hub keeps what's in the box, as [`CommentsEvent::Writing`] asks, so a comment kept there, from before the app
//! last stopped or from another client, opens the box again where it was left.

use client_ui::{MessageEditor, MessageOptions};
use gpui_kit::component::input::InputEvent;
use gpui_kit::{App, Context, FocusHandle, Focusable as _, SharedString, Window};
use protocol::model::{CommentDraft, CommentId, DiffComment, DiffSide};

use super::{Comments, CommentsEvent};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineAt {
    pub path: SharedString,
    pub side: DiffSide,
    pub line: u32,
    pub range: Option<protocol::model::CommentRange>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Away {
    Cancelled,
    Saved,
    Taken,
}

pub struct Draft {
    pub position: LineAt,
    pub editing: Option<CommentId>,
    pub editor: MessageEditor,
}

impl Comments {
    pub fn start_comment(&mut self, position: LineAt, window: &mut Window, cx: &mut Context<Self>) {
        self.write(position, None, String::new(), window, cx);
        window.focus(&self.draft_focus(cx), cx);
        cx.emit(CommentsEvent::Writing { at_once: true });
    }

    pub fn edit_comment(&mut self, id: &CommentId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(comment) = self.review.read(cx).comment(id).cloned() else { return };
        let position =
            LineAt { path: comment.path.into(), side: comment.side, line: comment.line, range: comment.range };
        self.write(position, Some(comment.id), comment.text, window, cx);
        window.focus(&self.draft_focus(cx), cx);
        cx.emit(CommentsEvent::Writing { at_once: true });
    }

    pub fn writing(&self, cx: &App) -> Option<CommentDraft> {
        let draft = self.draft.as_ref()?;
        let at = &draft.position;
        Some(CommentDraft {
            path: at.path.to_string(),
            side: at.side,
            line: at.line,
            range: at.range,
            editing: draft.editing.clone(),
            text: draft.editor.text(cx),
        })
    }

    /// It doesn't take the focus, since whoever's here may be typing elsewhere.
    pub fn take_writing(&mut self, kept: Option<&CommentDraft>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kept) = kept else {
            self.put_away_draft(Away::Taken, window, cx);
            return;
        };
        let position = LineAt { path: kept.path.clone().into(), side: kept.side, line: kept.line, range: kept.range };
        let Some(draft) = self.draft.as_mut() else {
            self.write(position, kept.editing.clone(), kept.text.clone(), window, cx);
            return;
        };
        if draft.position != position
            || draft.editing != kept.editing
            || *draft.editor.input.read(cx).text() != kept.text
        {
            draft.editor.dictation.update(cx, dictation_ui::Field::end);
        }
        (draft.position, draft.editing) = (position, kept.editing.clone());
        if *draft.editor.input.read(cx).text() != kept.text {
            draft.editor.restore_at_end(kept.text.clone(), window, cx);
        }
        self.update_dictation(cx);
        Self::relayout(cx);
    }

    fn draft_focus(&self, cx: &App) -> FocusHandle {
        self.draft.as_ref().map_or_else(|| self.focus.clone(), |draft| draft.editor.input.focus_handle(cx))
    }

    /// It leaves the focus where it is.
    fn write(
        &mut self,
        position: LineAt,
        editing: Option<CommentId>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(draft) = &self.draft {
            draft.editor.dictation.update(cx, dictation_ui::Field::end);
        }
        let options = MessageOptions::new(dictation_ui::Place::DiffComment, "Add a comment for the agent", 3..=6)
            .dictation_enabled(self.dictation_is_shown(&position));
        let changed =
            |this: &mut Self, _: &_, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>| match event {
                InputEvent::PressEnter { shift: false, .. } => this.save_draft(window, cx),
                // So Comment can say whether there's anything to save, and the hub keeps it.
                InputEvent::Change => {
                    cx.emit(CommentsEvent::Writing { at_once: false });
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
                InputEvent::PressEnter { shift: true, .. } => {}
            };
        let editor = MessageEditor::new(options, Self::about, Self::dictated, changed, window, cx);
        editor.restore_at_end(text, window, cx);
        self.draft = Some(Draft { position, editing, editor });
        Self::relayout(cx);
    }

    pub fn cancel_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.put_away_draft(Away::Cancelled, window, cx);
    }

    /// The hub goes on keeping it until the save reaches it, so a save that fails loses nothing.
    pub fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(draft) = &self.draft {
            let content = !draft.editor.text(cx).trim().is_empty();
            if draft.editor.dictation.update(cx, |field, cx| field.finish_before_submit(content, cx)) {
                return;
            }
        }
        let Some(saving) = self.writing(cx).filter(|writing| !writing.text.trim().is_empty()) else { return };
        if let Some(draft) = &self.draft {
            let within = self.dictated_within(cx);
            draft.editor.dictation.update(cx, |field, cx| field.sent(within, saving.text.clone(), cx));
        }
        self.put_away_draft(Away::Saved, window, cx);
        cx.emit(CommentsEvent::Save(saving));
    }

    /// Puts a comment that wasn't saved back in its box, unless another has opened since. It takes the focus back only
    /// from the same file where saving left it.
    pub fn give_back_writing(&mut self, saving: CommentDraft, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft.is_some() {
            return;
        }
        let position = LineAt { path: saving.path.into(), side: saving.side, line: saving.line, range: saving.range };
        let refocus = self.shows(&position) && self.focus.contains_focused(window, cx);
        self.write(position, saving.editing, saving.text, window, cx);
        if refocus {
            window.focus(&self.draft_focus(cx), cx);
        }
    }

    /// Return the keyboard to the lines after writing a comment.
    fn put_away_draft(&mut self, away: Away, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.draft.take() else { return };
        draft.editor.dictation.update(cx, dictation_ui::Field::end);
        if let Some(shown) = &self.shown
            && (away != Away::Taken || draft.editor.input.focus_handle(cx).is_focused(window))
        {
            window.focus(&shown.viewer.focus_handle(cx), cx);
        }
        if away == Away::Cancelled {
            cx.emit(CommentsEvent::Writing { at_once: true });
        }
        Self::relayout(cx);
    }

    pub fn delete_comment(&self, id: CommentId, cx: &mut Context<Self>) {
        self.review.update(cx, |r, cx| r.delete_comment(id, cx));
    }

    pub fn add_to_chat(&self, id: &CommentId, cx: &mut Context<Self>) {
        let Some(line) = self.review.read(cx).comment(id).map(DiffComment::for_agent) else { return };
        cx.emit(CommentsEvent::AddToChat(line));
    }
}
