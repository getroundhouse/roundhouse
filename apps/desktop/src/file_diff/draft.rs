//! The hub keeps what's in the box, as [`FileDiffEvent::Writing`] asks, so a comment kept there, from before the app
//! last stopped or from another client, opens the box again where it was left.

use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, SharedString, Subscription, Window,
};
use protocol::model::{CommentDraft, CommentId, DiffComment, DiffSide};

use super::{FileDiff, FileDiffEvent};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineAt {
    pub path: SharedString,
    pub side: DiffSide,
    pub line: u32,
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
    pub input: Entity<TextareaState>,
    pub dictation: Entity<dictation_ui::Field>,
    _events: Vec<Subscription>,
}

impl FileDiff {
    pub fn start_comment(&mut self, position: LineAt, window: &mut Window, cx: &mut Context<Self>) {
        self.write(position, None, String::new(), window, cx);
        window.focus(&self.draft_focus(cx), cx);
        cx.emit(FileDiffEvent::Writing { at_once: true });
    }

    pub fn edit_comment(&mut self, id: &CommentId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(comment) = self.review.read(cx).comment(id).cloned() else { return };
        let position = LineAt { path: comment.path.into(), side: comment.side, line: comment.line };
        self.write(position, Some(comment.id), comment.text, window, cx);
        window.focus(&self.draft_focus(cx), cx);
        cx.emit(FileDiffEvent::Writing { at_once: true });
    }

    pub fn writing(&self, cx: &App) -> Option<CommentDraft> {
        let draft = self.draft.as_ref()?;
        let at = &draft.position;
        Some(CommentDraft {
            path: at.path.to_string(),
            side: at.side,
            line: at.line,
            editing: draft.editing.clone(),
            text: draft.input.read(cx).text().to_string(),
        })
    }

    /// It doesn't take the focus, since whoever's here may be typing elsewhere.
    pub fn take_writing(&mut self, kept: Option<&CommentDraft>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kept) = kept else {
            self.put_away_draft(Away::Taken, window, cx);
            return;
        };
        let position = LineAt { path: kept.path.clone().into(), side: kept.side, line: kept.line };
        let Some(draft) = self.draft.as_mut() else {
            self.write(position, kept.editing.clone(), kept.text.clone(), window, cx);
            return;
        };
        if draft.position != position || draft.editing != kept.editing || *draft.input.read(cx).text() != kept.text {
            draft.dictation.update(cx, dictation_ui::Field::end);
        }
        (draft.position, draft.editing) = (position, kept.editing.clone());
        let input = draft.input.clone();
        if *input.read(cx).text() != kept.text {
            let (text, end) = (kept.text.clone(), kept.text.len());
            input.update(cx, |input, cx| {
                input.set_value(text, window, cx);
                input.set_selected_range(end..end, cx);
            });
        }
        self.set_dictation_enabled(self.dictation_enabled, cx);
        self.lay_out_again(cx);
    }

    fn draft_focus(&self, cx: &App) -> FocusHandle {
        self.draft.as_ref().map_or_else(|| self.focus.clone(), |draft| draft.input.focus_handle(cx))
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
            draft.dictation.update(cx, dictation_ui::Field::end);
        }
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 6)
                .submit_on_enter(true)
                .placeholder("Add a comment for the agent")
        });
        let events = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { shift: false, .. } => this.save_draft(window, cx),
            // So Comment can say whether there's anything to save, and the hub keeps it.
            InputEvent::Change => {
                cx.emit(FileDiffEvent::Writing { at_once: false });
                cx.notify();
            }
            _ => {}
        });
        let end = text.len();
        input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.set_selected_range(end..end, cx);
        });
        let (dictation, mut subscriptions) = self.attach_dictation(&input, &position, window, cx);
        subscriptions.push(events);
        self.draft = Some(Draft { position, editing, input, dictation, _events: subscriptions });
        self.lay_out_again(cx);
    }

    pub fn cancel_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.put_away_draft(Away::Cancelled, window, cx);
    }

    /// The hub goes on keeping it until the save reaches it, so a save that fails loses nothing.
    pub fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(draft) = &self.draft {
            let content = !draft.input.read(cx).text().to_string().trim().is_empty();
            if draft.dictation.update(cx, |field, cx| field.finish_before_submit(content, cx)) {
                return;
            }
        }
        let Some(saving) = self.writing(cx).filter(|writing| !writing.text.trim().is_empty()) else { return };
        if let Some(draft) = &self.draft {
            let within = self.dictated_within(cx);
            draft.dictation.update(cx, |field, cx| field.sent(within, saving.text.clone(), cx));
        }
        self.put_away_draft(Away::Saved, window, cx);
        cx.emit(FileDiffEvent::Save(saving));
    }

    /// Puts a comment that wasn't saved back in its box, unless another has opened since. It takes the focus back only
    /// from the diff, where saving left it: the tab or its lines.
    pub fn give_back_writing(&mut self, saving: CommentDraft, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft.is_some() {
            return;
        }
        let refocus = self.focus.contains_focused(window, cx);
        let position = LineAt { path: saving.path.into(), side: saving.side, line: saving.line };
        self.write(position, saving.editing, saving.text, window, cx);
        if refocus {
            window.focus(&self.draft_focus(cx), cx);
        }
    }

    /// Put away here, its focus comes back to the diff so the window's keys still work.
    fn put_away_draft(&mut self, away: Away, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.draft.take() else { return };
        draft.dictation.update(cx, dictation_ui::Field::end);
        if away != Away::Taken || draft.input.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus, cx);
        }
        if away == Away::Cancelled {
            cx.emit(FileDiffEvent::Writing { at_once: true });
        }
        self.lay_out_again(cx);
    }

    pub fn delete_comment(&self, id: CommentId, cx: &mut Context<Self>) {
        self.review.update(cx, |r, cx| r.delete_comment(id, cx));
    }

    pub fn add_to_chat(&self, id: &CommentId, cx: &mut Context<Self>) {
        let Some(line) = self.review.read(cx).comment(id).map(DiffComment::for_agent) else { return };
        cx.emit(FileDiffEvent::AddToChat(line));
    }
}
