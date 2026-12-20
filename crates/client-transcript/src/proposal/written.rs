//! The answer typed under one question. Switching to a choice keeps the draft but sends only the choice.

use client_ui::{MessageEditor, MessageOptions};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::component::{Size, h_flex};
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};
use look::{Type, Typeset as _};
use protocol::model::{ProposalPart, Proposed, RevisionStanding};

use super::answering::Answering;
use super::view::ProposalView;

pub(super) struct WriteIn {
    pub(super) editor: MessageEditor,
    pub(super) selected: bool,
}

impl WriteIn {
    pub(super) fn text(&self, cx: &App) -> String {
        self.editor.text(cx).trim().to_string()
    }
}

impl Answering {
    /// Keep a field only for the question it was written under. The order can change in a revision.
    pub(super) fn carry_writing(&mut self, from: &Proposed, to: &Proposed) {
        let mut fields = std::mem::take(&mut self.written);
        self.written = to
            .questions
            .iter()
            .map(|question| {
                let at = super::held::original_question(from, to, question)?;
                fields.get_mut(at)?.take()
            })
            .collect();
    }
}

impl ProposalView {
    fn writing_changed(
        &mut self,
        input: &Entity<TextareaState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.accepts_input() || !matches!(event, InputEvent::Change | InputEvent::Focus) {
            return;
        }
        // A revision can move the question while its editor keeps focus.
        let Some(at) = self
            .answering
            .written
            .iter()
            .position(|field| field.as_ref().is_some_and(|field| field.editor.input == *input))
        else {
            return;
        };
        let written = !input.read(cx).text().to_string().trim().is_empty();
        if written {
            self.choose(at, None, cx);
        }
        if let Some(Some(field)) = self.answering.written.get_mut(at) {
            field.selected = written;
        }
        cx.notify();
    }

    fn write_in(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let going = self.answering.going();
        let enabled = self.dictates();
        let slot = self.answering.written.get_mut(at)?;
        let field = slot.get_or_insert_with(|| {
            let options = MessageOptions::new(dictation_ui::Place::ProposalAnswer, "Write your own answer", 2..=6)
                .enter_inserts_newline()
                .dictation_enabled(enabled);
            let editor =
                MessageEditor::new(options, Self::about, Self::dictation_event, Self::writing_changed, window, cx);
            WriteIn { editor, selected: false }
        });
        let header = &self.proposal.current.proposed.questions.get(at)?.header;
        let input = field
            .editor
            .writing_area(
                &self.references.links,
                Size::default(),
                None,
                |input| input.readonly(going).aria_label(format!("Your answer to {header}")),
                window,
                cx,
            )
            .id(gpui_kit::ElementId::Name(format!("proposal-written-{at}").into()))
            .relative()
            .child(field.editor.dictation.read(cx).edge())
            .test_support();
        let button = field.selected.then(|| {
            super::answering::chosen_button(("written-chosen", at).into())
                .on_click(cx.listener(move |this, _, _, cx| this.choose(at, None, cx)))
        });
        Some(writing(input, button, window).into_any_element())
    }

    pub(super) fn write_ins(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Option<AnyElement>> {
        let n = self.proposal.current.proposed.questions.len();
        match self.proposal.standing() {
            RevisionStanding::Waiting => {
                self.answering.written.resize_with(n, || None);
                (0..n).map(|at| self.write_in(at, window, cx)).collect()
            }
            RevisionStanding::Replied(reply) => reply
                .answers
                .iter()
                .map(|answer| match answer {
                    ProposalPart::Written { text } => Some(written(text, window).into_any_element()),
                    ProposalPart::Chosen { .. } | ProposalPart::Undecided | ProposalPart::Unknown => None,
                })
                .collect(),
            RevisionStanding::Chose(_)
            | RevisionStanding::AnotherRound(_)
            | RevisionStanding::Responded
            | RevisionStanding::Withdrawn(_) => Vec::new(),
        }
    }
}

fn writing(input: impl gpui_kit::IntoElement, chosen: Option<look::Button>, window: &Window) -> look::Card {
    let label = chosen.map(|button| {
        h_flex().justify_between().child(div().typeset(Type::Heading, window).child("Your answer")).child(button)
    });
    look::card(look::CardKind::InPlace, look::CardWidth::Fills).children(label).child(input)
}

fn written(text: &str, window: &Window) -> look::Card {
    look::card(look::CardKind::InPlace, look::CardWidth::Fills)
        .child(div().typeset(Type::Heading, window).child("Written answer"))
        .child(text.to_string())
}
