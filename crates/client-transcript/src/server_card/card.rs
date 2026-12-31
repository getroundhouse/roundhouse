use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use client_ui::{CardVisibility, Response, TranscriptCard};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, Div, EventEmitter, IntoElement, ParentElement as _, Render, Styled as _, Window, div,
};
use look::{ButtonKind, ControlSize, FieldNote, Space, Type, Typeset as _};
use protocol::capability::asking::{Field, ServerAnswer, ServerRequest, ServerWants};

use super::choice;
use super::fields::Entry;
use crate::selection::Selection;
use crate::texts::{Draws, TextAt, Texts, Written};
use crate::transcript::ServerMark;

pub(crate) struct ServerCard {
    pub(super) request: Rc<ServerRequest>,
    pub(super) entries: Vec<Entry>,
    pub(super) sending: bool,
    texts: Texts,
    drawn: Rc<Cell<Option<CardVisibility>>>,
    pub(crate) mark: ServerMark,
}

impl EventEmitter<ServerAnswer> for ServerCard {}

impl ServerCard {
    pub(crate) fn new(
        request: Rc<ServerRequest>,
        drawn: Rc<Cell<Option<CardVisibility>>>,
        mark: ServerMark,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let card = cx.weak_entity();
        let texts = Texts::new(move |_, cx| {
            let _ = card.update(cx, |_, cx| cx.notify());
        });
        let entries = if choice::single(&request).is_some() {
            Vec::new()
        } else {
            fields(&request).iter().map(|field| Entry::new(field, window, cx)).collect()
        };
        Self { request, drawn, mark, texts, entries, sending: false }
    }

    pub(crate) fn set_sending(&mut self, sending: bool, cx: &mut Context<Self>) {
        if self.sending != sending {
            self.sending = sending;
            cx.notify();
        }
    }

    pub(super) fn send(&mut self, answer: ServerAnswer, cx: &mut Context<Self>) {
        if !self.sending && self.request.takes(&answer) {
            self.set_sending(true, cx);
            cx.emit(answer);
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let mut values = BTreeMap::new();
        for (field, entry) in fields(&self.request).iter().zip(&self.entries) {
            if entry.add_to(&mut values, field, cx).is_err() {
                return;
            }
        }
        self.send(ServerAnswer::Accept { values }, cx);
    }

    pub(super) fn decline(&self, cx: &Context<Self>) -> look::Button {
        look::button("decline", ButtonKind::Outlined, ControlSize::Regular, "Decline")
            .off(self.sending)
            .on_click(cx.listener(|card, _, _, cx| card.send(ServerAnswer::Decline, cx)))
    }

    fn buttons(&self, valid: bool, cx: &Context<Self>) -> Div {
        let size = ControlSize::Regular;
        let verb = if self.entries.is_empty() { "Confirm" } else { "Submit" };
        let cancel = look::button("cancel", ButtonKind::Quiet, size, "Cancel")
            .off(self.sending)
            .on_click(cx.listener(|card, _, _, cx| card.send(ServerAnswer::Cancel, cx)));
        let submit = look::button("submit", ButtonKind::Main, size, verb)
            .off(self.sending || !valid)
            .on_click(cx.listener(|card, _, _, cx| card.submit(cx)));
        h_flex().gap(Space::Small).child(cancel).child(div().flex_1()).child(self.decline(cx)).child(submit)
    }

    fn form(&self, mut body: Div, window: &mut Window, cx: &mut Context<Self>) -> (Div, Div) {
        let mut valid = matches!(self.request.wants, ServerWants::Form { .. });
        let mut values = BTreeMap::new();
        for (index, (field, entry)) in fields(&self.request).iter().zip(&self.entries).enumerate() {
            let error = entry.add_to(&mut values, field, cx).err();
            valid &= error.is_none();
            body = self.add_field(body, field, index, error, window, cx);
        }
        let answer = ServerAnswer::Accept { values };
        if valid && !answer.fits() {
            body = body.child(FieldNote::Error("The answers are too large. Shorten them before submitting.".into()));
            valid = false;
        }
        (body, self.buttons(valid, cx))
    }

    fn draw(&self, window: &mut Window, cx: &mut Context<Self>) -> look::Card {
        let choice = choice::single(&self.request);
        let mut body = v_flex().gap(Space::Large);
        if !self.request.message.is_empty() {
            let draws = if choice.is_some() { Draws::ServerChoice } else { Draws::Server };
            body = body.child(message(&self.texts, &self.request.message, draws, cx));
        }
        let (body, actions, end) = if let Some((field, options)) = choice {
            (body, self.choice(field, options, window, cx), Some(self.close(cx)))
        } else {
            let (body, actions) = self.form(body, window, cx);
            (body, actions, None)
        };
        let drawn = self.drawn.clone();
        let response = Response::Pinned(actions, Box::new(move |visible| drawn.set(Some(visible))));
        let mark = self.mark.clone().into_any_element();
        TranscriptCard::with_mark(mark, self.mark.title(), body, response, end, window)
    }
}

impl Render for ServerCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().w_full().typeset(Type::Body, window).child(self.draw(window, cx))
    }
}

fn fields(request: &ServerRequest) -> &[Field] {
    match &request.wants {
        ServerWants::Form { fields } => fields,
        ServerWants::Page { .. } | ServerWants::Unknown => &[],
    }
}

pub(crate) fn markdown(source: &str, cx: &mut App) -> AnyElement {
    message(&Texts::new(|_, _| {}), source, Draws::Server, cx)
}

fn message(texts: &Texts, source: &str, draws: Draws, cx: &App) -> AnyElement {
    let selection = Selection::new(texts.clone(), cx.focus_handle());
    let at = TextAt::on_page(0);
    let written = Written::unfound(at, "server-message".into(), source);
    let (text, parsing) = texts.measuring(|| texts.drawing(at.of, || texts.draw(&selection, &written, draws)));
    // Show the full request even while a long message is being parsed.
    if parsing { div().child(text).child(source.to_owned()).into_any_element() } else { text }
}
