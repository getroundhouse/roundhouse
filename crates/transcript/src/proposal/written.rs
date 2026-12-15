//! The answer typed under one question. Switching to a choice keeps the draft but sends only the choice.

use gpui_kit::component::h_flex;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window, div,
};
use look::{Type, Typeset as _};
use protocol::model::{ProposalPart, Proposed, RevisionStanding};

use super::answering::Answering;
use super::view::ProposalView;

pub(super) struct WriteIn {
    pub(super) input: Entity<TextareaState>,
    pub(super) selected: bool,
    _events: Subscription,
}

impl WriteIn {
    pub(super) fn text(&self, cx: &App) -> String {
        self.input.read(cx).text().to_string().trim().to_string()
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
    fn write_in(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let going = self.answering.going();
        let slot = self.answering.written.get_mut(at)?;
        if slot.is_none() {
            let input =
                cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6).placeholder("Write your own answer"));
            let events = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, _, cx| {
                if !this.takes_a_note() || !matches!(event, InputEvent::Change | InputEvent::Focus) {
                    return;
                }
                let Some(at) = this
                    .answering
                    .written
                    .iter()
                    .position(|field| field.as_ref().is_some_and(|field| field.input == *input))
                else {
                    return;
                };
                let written = !input.read(cx).text().to_string().trim().is_empty();
                if written {
                    this.choose(at, None, cx);
                }
                if let Some(Some(field)) = this.answering.written.get_mut(at) {
                    field.selected = written;
                }
                cx.notify();
            });
            *slot = Some(WriteIn { input, selected: false, _events: events });
        }
        let field = slot.as_ref()?;
        let input = div()
            .id(gpui_kit::ElementId::Name(format!("proposal-written-{at}").into()))
            .w_full()
            .child(
                Textarea::new(&field.input)
                    .appearance(false)
                    .readonly(going)
                    .aria_label(format!("Your answer to {}", self.proposal.current.proposed.questions.get(at)?.header)),
            )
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
