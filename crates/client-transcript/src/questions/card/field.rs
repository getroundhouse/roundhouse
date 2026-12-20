use client_core::hints::{Around, Field};
use client_ui::{MessageEditor, MessageOptions};
use gpui_kit::component::input::InputEvent;
use gpui_kit::{Context, Window};

use super::{Page, QuestionCard, QuestionEdit};

impl Page {
    pub(super) fn write(&mut self, index: usize, words: String, window: &mut Window, cx: &mut Context<QuestionCard>) {
        let options = MessageOptions::new(dictation_ui::Place::Answer, self.placeholder(), 2..=6)
            .enter_inserts_newline()
            .dictation_enabled(false);
        let editor = MessageEditor::new(
            options,
            move |card, typed, cx| {
                let question = &card.pages[index].item.question;
                let transcript = card.transcript.as_ref().and_then(gpui_kit::WeakEntity::upgrade);
                let around = transcript.as_ref().map_or_else(Around::default, |t| t.read(cx).dictation_around(cx));
                let within = dictation_ui::Within {
                    workspace: around.workspace.as_ref().map(|w| w.shown.workspace().id.to_string()),
                    chat: transcript.as_ref().map(|t| t.read(cx).session_id().to_string()),
                    said_out_loud: false,
                };
                dictation_ui::About::new(within, Field::Answer { typed, question, around }.picked())
            },
            |_, event, _, cx| {
                if let dictation_ui::Event::Error(error) = event {
                    cx.emit(QuestionEdit::Error(error.clone()));
                }
                cx.notify();
            },
            |_, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    QuestionCard::changed(cx);
                }
            },
            window,
            cx,
        );
        editor.restore_at_end(words, window, cx);
        self.writing = Some(editor);
    }
}

impl QuestionCard {
    pub(super) fn ensure_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let grouped = self.pages.len() > 1;
        let page = &mut self.pages[self.showing];
        if page.can_write()
            && page.writing.is_none()
            && (grouped || page.item.question.options.is_empty() || page.saved.is_some())
        {
            let words = page.saved.take().unwrap_or_default();
            page.write(self.showing, words, window, cx);
        }
        if let Some(editor) = &page.writing {
            editor.dictation.update(cx, |field, cx| field.set_enabled(true, cx));
        }
    }

    pub(super) fn start_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = &mut self.pages[self.showing];
        if page.can_write() && page.writing.is_none() {
            page.write(self.showing, String::new(), window, cx);
            if let Some(editor) = &page.writing {
                editor.dictation.update(cx, |field, cx| field.set_enabled(true, cx));
                editor.input.update(cx, |input, cx| input.focus(window, cx));
            }
            Self::changed(cx);
        }
    }
}
