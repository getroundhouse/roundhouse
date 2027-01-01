use client_ui::references::References;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
};
use look::Typeset as _;
use protocol::event::LinkedImage;
use protocol::model::{OptionLetter, OptionPlace, ProposalOption, ProposalQuestion, ProposalRevision, RevisionNumber};

use super::answering::Choosing;
use crate::find::{Marks, marked_with_layout};
use crate::linked_images::LinkedImages;
use crate::selection::{Pieces, Selection};
use crate::texts::{Draws, Plain, TextAt, Texts, Written};

pub(super) struct Part {
    pub(super) label: SharedString,
    /// Only when there's more than one question.
    pub(super) under: bool,
    pub(super) element: AnyElement,
    /// For a key that moves the end of what's selected to its start.
    pub(super) first: usize,
}

pub(super) struct Writing<'a> {
    pub(super) texts: &'a Texts,
    pub(super) selection: &'a Selection,
    pub(super) images: (&'a LinkedImages<()>, &'a [LinkedImage]),
    pub(super) references: &'a References<()>,
    pub(super) area: ElementId,
    pub(super) drawn: usize,
}

impl Writing<'_> {
    fn next(&mut self) -> TextAt {
        self.drawn += 1;
        TextAt::on_page(self.drawn - 1)
    }

    /// `key` stays the same while it's the same text.
    fn markdown(&mut self, key: &str, text: &str) -> AnyElement {
        let written = Written::unfound(self.next(), ElementId::Name(key.to_string().into()), text);
        let (linked, kept) = self.images;
        let draws = Draws::agent(linked, self.references, (), (kept, &[]), self.selection.file_links.as_ref());
        self.texts.draw(self.selection, &written.in_area(self.area.clone()), draws)
    }

    /// Selected and copied as its Markdown is.
    fn plain(&mut self, key: &str, text: &str) -> AnyElement {
        let said: SharedString = text.trim().to_string().into();
        let (drawn, layout) = marked_with_layout(said.clone(), &Marks::default(), &[], Some(self.area.clone()));
        let element = ElementId::Name(key.to_string().into());
        let plain = Plain {
            at: self.next().into(),
            element,
            area: self.area.clone(),
            drawn,
            said: said.into(),
            pieces: Pieces::whole(layout),
        };
        self.texts.draw_plain(self.selection, plain)
    }
}

pub(super) fn parts(
    revision: &ProposalRevision,
    writing: &mut Writing<'_>,
    choosing: &Choosing<'_>,
    mut written: Vec<Option<AnyElement>>,
    window: &Window,
    cx: &App,
) -> Vec<Part> {
    let mut parts = Vec::new();
    if !revision.changed.trim().is_empty() {
        let before = RevisionNumber(revision.number.0.saturating_sub(1));
        let first = writing.drawn;
        let changed = writing.markdown("changed", &revision.changed);
        let heading = div().typeset(look::Type::Heading, window).child(format!("What changed since revision {before}"));
        let element = section(heading).child(changed).into_any_element();
        parts.push(Part { label: "What changed".into(), under: false, element, first });
    }
    let proposed = &revision.proposed;
    if !proposed.context.trim().is_empty() {
        let first = writing.drawn;
        let context = writing.markdown("context", &proposed.context);
        let element = section(heading("Context", window)).child(context).into_any_element();
        parts.push(Part { label: "Context".into(), under: false, element, first });
    }
    let several = proposed.questions.len() > 1;
    for (at, question) in proposed.questions.iter().enumerate() {
        let undecided = matches!(revision.response.as_ref(), Some(protocol::model::Response::Replied(reply))
            if matches!(reply.answers.get(at), Some(protocol::model::ProposalPart::Undecided)));
        parts.push(asked(at, question, undecided, writing, window, cx));
        for place in question.places() {
            let Some((letter, option)) = question.named(place) else { continue };
            let recommended = question.recommended.as_ref().is_some_and(|r| r.option == place);
            let label = format!("{letter} · {}", option.label.trim()).into();
            let choose = choosing.button(at, place, letter);
            let first = writing.drawn;
            let offered = Offered { question: at, place, letter, option, recommended };
            let element = option_card(&offered, choose, writing, window, cx);
            parts.push(Part { label, under: several, element, first });
        }
        if let Some(part) = recommendation(at, question, writing, window) {
            parts.push(Part { under: several, ..part });
        }
        if let Some(field) = written.get_mut(at).and_then(Option::take)
            && let Some(mut last) = parts.pop()
        {
            last.element = v_flex().w_full().child(last.element).child(spaced(field)).into_any_element();
            parts.push(last);
        }
    }
    parts
}

fn asked(
    at: usize,
    question: &ProposalQuestion,
    undecided: bool,
    writing: &mut Writing<'_>,
    window: &Window,
    cx: &App,
) -> Part {
    let first = writing.drawn;
    let colors = look::colors(cx);
    let header = div().typeset(look::Type::Detail, window).text_color(colors.text_muted).child(if undecided {
        format!("{} · Undecided", question.header.trim())
    } else {
        question.header.trim().to_string()
    });
    let text =
        div().typeset(look::Type::Heading, window).child(writing.plain(&format!("question-{at}"), &question.text));
    let details =
        (!question.details.trim().is_empty()).then(|| writing.markdown(&format!("details-{at}"), &question.details));
    let element = section(v_flex().gap(look::Space::XSmall).child(header).child(text)).children(details);
    let label = question.header.trim().to_string().into();
    Part { label, under: false, element: element.into_any_element(), first }
}

/// One of the options a question offers.
struct Offered<'a> {
    /// Which of the proposal's questions offers it.
    question: usize,
    place: OptionPlace,
    letter: OptionLetter,
    option: &'a ProposalOption,
    recommended: bool,
}

fn option_card(
    offered: &Offered<'_>,
    choose: Option<AnyElement>,
    writing: &mut Writing<'_>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let &Offered { question, place, letter, option, recommended } = offered;
    let colors = look::colors(cx);
    let key = |part: &str| format!("option-{question}-{}-{part}", place.index());
    let label = div().min_w_0().typeset(look::Type::Heading, window).child(writing.plain(&key("label"), &option.label));
    let named = h_flex()
        .flex_1()
        .min_w_0()
        .gap(look::Space::Small)
        .child(look::badge(look::BadgeKind::Plain, letter.to_string()))
        .child(label)
        .when(recommended, |named| named.child(look::badge(look::BadgeKind::Plain, "Recommended")));
    let top = h_flex()
        .gap(look::Space::Small)
        .child(named)
        .when_some(choose, |top, choose| top.child(div().flex_none().child(choose)));
    let description = (!option.description.trim().is_empty()).then(|| {
        div()
            .typeset(look::Type::Body, window)
            .text_color(colors.text_muted)
            .child(writing.plain(&key("description"), &option.description))
    });
    let body = (!option.body.trim().is_empty()).then(|| writing.markdown(&key("body"), &option.body));
    // In the proposal's tab rather than the chat, so set in place.
    let card =
        look::card(look::CardKind::InPlace, look::CardWidth::Fills).child(top).children(description).children(body);
    spaced(card).into_any_element()
}

fn recommendation(at: usize, question: &ProposalQuestion, writing: &mut Writing<'_>, window: &Window) -> Option<Part> {
    let recommended = question.recommended.as_ref()?;
    let (letter, option) = question.named(recommended.option)?;
    let named = format!("{letter} · {}", option.label.trim());
    let first = writing.drawn;
    let named = div().typeset(look::Type::Body, window).child(writing.plain(&format!("recommended-{at}"), &named));
    let why = (!recommended.why.trim().is_empty()).then(|| writing.markdown(&format!("why-{at}"), &recommended.why));
    let element = section(heading("Recommendation", window)).child(named).children(why).into_any_element();
    Some(Part { label: "Recommendation".into(), under: false, element, first })
}

fn section(heading: impl IntoElement) -> Div {
    spaced(v_flex().w_full().gap(look::Space::Small).child(heading))
}

fn spaced(part: impl IntoElement) -> Div {
    div().w_full().pb(look::Space::XLarge).child(part)
}

fn heading(text: &'static str, window: &Window) -> Div {
    div().typeset(look::Type::Heading, window).child(text)
}
