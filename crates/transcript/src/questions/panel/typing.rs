use client_ui::{MessageEditor, MessageOptions};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::{App, AppContext as _, Context, Entity, Subscription, Window};

use super::QuestionPanel;

pub(super) enum Other {
    Text(MessageEditor),
    Secret { input: Entity<InputState>, _events: Subscription },
}

impl Other {
    pub(super) fn text(&self, cx: &App) -> String {
        match self {
            Self::Text(editor) => editor.text(cx),
            Self::Secret { input, .. } => input.read(cx).text().to_string(),
        }
    }

    pub(super) fn dictation(&self) -> Option<&Entity<dictation_ui::Field>> {
        match self {
            Self::Text(editor) => Some(&editor.dictation),
            Self::Secret { .. } => None,
        }
    }
}

impl QuestionPanel {
    pub(super) fn type_other(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.other(self.showing, window, cx) {
            Some(Other::Text(editor)) => editor.input.update(cx, |i, cx| i.focus(window, cx)),
            Some(Other::Secret { input, .. }) => input.update(cx, |i, cx| i.focus(window, cx)),
            None => {}
        }
    }

    /// What's typed is chosen while there's any, and Enter goes on to the next question.
    pub(super) fn other(&mut self, q: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<&Other> {
        if !self.asks.can_type(q) {
            return None;
        }
        let slot = &mut self.asked.get_mut(q)?.other;
        Some(slot.get_or_insert_with(|| {
            if self.asks.secret(q) {
                let input = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("Secret answer"));
                let events = cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, window, cx| {
                    let has_text = !input.read(cx).text().to_string().trim().is_empty();
                    this.typed_changed(q, has_text, event, window, cx);
                });
                return Other::Secret { input, _events: events };
            }
            let options = MessageOptions::new(dictation_ui::Place::Answer, self.asks.typing_row_says(), 1..=6)
                .dictation_enabled(self.dictation_enabled && q == self.showing && !self.answered);
            let changed = move |this: &mut Self,
                                input: &Entity<TextareaState>,
                                event: &InputEvent,
                                window: &mut Window,
                                cx: &mut Context<Self>| {
                let has_text = !input.read(cx).text().to_string().trim().is_empty();
                this.typed_changed(q, has_text, event, window, cx);
            };
            Other::Text(MessageEditor::new(
                options,
                move |panel, typed, cx| panel.answer_about(q, typed, cx),
                move |panel, event, window, cx| panel.dictation_event(q, event, window, cx),
                changed,
                window,
                cx,
            ))
        }))
    }

    fn typed_changed(
        &mut self,
        q: usize,
        has_text: bool,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change | InputEvent::Focus => {
                let chosen = self.asked.get_mut(q).is_some_and(|asked| {
                    let before = asked.choice.clone();
                    asked.choice.typed(has_text, asked.question.several());
                    asked.choice != before
                });
                if chosen || matches!(event, InputEvent::Change) {
                    self.answering(false, cx);
                }
                cx.notify();
            }
            InputEvent::PressEnter { shift: false, .. } => self.enter_in_the_typing_row(q, window, cx),
            InputEvent::PressEnter { .. } | InputEvent::Blur => {}
        }
    }

    /// With nothing typed there, where [`Asks`] says an option chosen before mustn't be sent from the row, it leaves
    /// the row instead, as Escape does.
    ///
    /// [`Asks`]: super::Asks
    pub(super) fn enter_in_the_typing_row(&mut self, q: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.once_dictated(super::dictating::Then::Typed, cx) {
            return;
        }
        let typed = self.asked.get(q).is_some_and(|asked| asked.choice.other());
        if typed || self.asks.sends_a_chosen_option_from_the_typing_row() {
            self.go_on(window, cx);
        } else {
            self.show(q, window, cx);
            // Quiet again, as when it's just come, so a second Enter, or one held down, sends nothing either.
            self.quiet_until = cx.background_executor().now() + super::SETTLE;
        }
    }
}
