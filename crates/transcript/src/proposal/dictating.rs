//! The note and each written answer can dictate while the proposal is visible and accepts input.
//! Hiding it ends the recording and keeps the words already inserted.

use client_core::hints::{Around, Field};
use gpui_kit::{App, Context, Entity, Window};
use protocol::model::ProposalPart;

use super::answering::ProposalEvent;
use super::view::ProposalView;

impl ProposalView {
    /// Sets whether it's in sight, which is in front, in a workspace that's showing.
    pub fn set_in_sight(&mut self, in_sight: bool, cx: &mut Context<Self>) {
        self.in_sight = in_sight;
        if self.references.links.set_shown(in_sight) {
            cx.notify();
        }
        self.follow_dictation(cx);
    }

    /// Whose hint words come after the proposal's words.
    pub fn set_dictation_hints(&mut self, hints: impl for<'a> Fn(&'a App) -> Around<'a> + 'static) {
        self.dictation_hints = Some(Box::new(hints));
    }

    pub(super) fn dictates(&self) -> bool {
        self.in_sight && self.accepts_input()
    }

    fn fields(&self) -> impl Iterator<Item = &Entity<dictation_ui::Field>> {
        let note = self.answering.note.iter().map(|note| &note.dictation);
        let answers = self.answering.written.iter().flatten().map(|answer| &answer.editor.dictation);
        note.chain(answers)
    }

    pub(super) fn follow_dictation(&mut self, cx: &mut Context<Self>) {
        let dictates = self.dictates();
        for field in self.fields() {
            field.update(cx, |field, cx| field.set_enabled(dictates, cx));
        }
    }

    pub(super) fn end_dictation(&mut self, cx: &mut Context<Self>) {
        for field in self.fields() {
            field.update(cx, dictation_ui::Field::end);
        }
    }

    pub(super) fn has_live_words(&self, cx: &App) -> bool {
        self.fields().any(|field| field.read(cx).has_live_words())
    }

    /// Send waits for the last words wherever in the proposal they were spoken.
    pub(super) fn once_dictated(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(field) = self.fields().find(|field| field.read(cx).is_dictating()) else { return false };
        let ready = self.open();
        field.update(cx, |field, cx| field.finish_before_submit(ready, cx))
    }

    pub(super) fn dictation_event(&mut self, event: &dictation_ui::Event, _: &mut Window, cx: &mut Context<Self>) {
        match event {
            dictation_ui::Event::Error(message) => cx.emit(ProposalEvent::Error(message.clone())),
            dictation_ui::Event::Ended { submit: true } => self.send(cx),
            dictation_ui::Event::Ended { submit: false } | dictation_ui::Event::Started => {}
        }
        cx.notify();
    }

    /// The words to favour: what's typed in it, the proposal's, then what the app adds.
    pub(super) fn about(&self, typed: &str, cx: &App) -> dictation_ui::About {
        let around = self.dictation_hints.as_ref().map_or_else(Around::default, |hints| hints(cx));
        let proposal = &self.proposal.current.proposed;
        let picked = Field::ProposalNote { typed: Some(typed), proposal, around }.picked();
        dictation_ui::About::new(self.dictated_within(), picked)
    }

    fn dictated_within(&self) -> dictation_ui::Within {
        dictation_ui::Within {
            workspace: Some(self.proposal.workspace_id.to_string()),
            chat: Some(self.proposal.session_id.to_string()),
            said_out_loud: false,
        }
    }

    /// Keep only written answers included in this reply. Switching to a choice leaves an unsent draft in the editor.
    pub(super) fn sent_fields(&self, answers: &[ProposalPart], note: &str, cx: &mut Context<Self>) {
        if let Some(editor) = &self.answering.note {
            editor.dictation.update(cx, |field, cx| field.sent(self.dictated_within(), note.to_owned(), cx));
        }
        if let Some(first) = self.answering.written.iter().flatten().next() {
            let text = answers
                .iter()
                .filter_map(|answer| match answer {
                    ProposalPart::Written { text } => Some(text.as_str()),
                    ProposalPart::Chosen { .. } | ProposalPart::Undecided | ProposalPart::Unknown => None,
                })
                .collect::<Vec<_>>()
                .join("\n\n");
            first.editor.dictation.update(cx, |field, cx| field.sent(self.dictated_within(), text, cx));
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn dictating(&self, cx: &App) -> bool {
        self.fields().any(|field| field.read(cx).is_dictating())
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn note_text(&self, cx: &App) -> String {
        self.answering.note.as_ref().map_or_default(|note| note.text(cx))
    }
}
