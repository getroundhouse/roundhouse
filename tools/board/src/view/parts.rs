//! The board's own parts, each laid out and drawn in `look`'s values.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px};
use look::{Colors, Corner, Space};

use super::canvas::{Canvas, OnCanvas as _};
use super::measured::holding;
use super::nodes::{SAYS_WIDTH, nodes, placed, said, sized, wrapped};
use super::pins::Pins;
use crate::model::{Address, Board, Group, Note, Question, Rail, Section, Sizing, Status, Step};

const STATUS_HEIGHT: f32 = 20.0;
/// A note's widest, unless it's given a width.
pub(super) const NOTE_WIDTH: f32 = 240.0;
/// The rail's, unless it's given a width.
const RAIL_WIDTH: f32 = 400.0;
/// A section's name and what it says, in the column before what it holds, when it's named beside it.
const GUTTER: f32 = 400.0;

pub(super) fn status(status: Status, colors: &Colors, window: &Window) -> AnyElement {
    let (words, ink) = match status {
        Status::Exploring => ("Exploring", colors.text_muted),
        Status::ReadyForReview => ("Ready for review", colors.needs_you),
        Status::Ready => ("Ready", colors.done),
    };
    h_flex()
        .h(px(STATUS_HEIGHT))
        .px(Space::Small)
        .bg(colors.raised)
        .rounded(Corner::InlineControl.radius())
        .canvas(Canvas::Label, window)
        .text_color(ink)
        .child(words)
        .into_any_element()
}

/// Its status alone on the first line, its title, and what it's for.
pub(super) fn head(board: &Board, address: &Address, colors: &Colors, window: &Window) -> AnyElement {
    // As wide as what it says, not the column, so what's placed beside it isn't over it.
    v_flex()
        .self_start()
        .items_start()
        .child(status(board.status, colors, window))
        .child(set(&board.title, Canvas::Title, colors.text, window).mt(Space::Medium))
        .when_some(board.says.as_ref(), |head, says| {
            head.child(said(says, SAYS_WIDTH, &address.then(Step::Says), colors, window).mt(Space::Small))
        })
        .into_any_element()
}

/// Where a section's name goes.
#[derive(Clone, Copy)]
pub(super) enum Named {
    /// In a column before what it holds, so the names run down the board's left edge.
    Beside,
    /// Over what it holds, for a section beside another, so its name isn't between it and the section before it.
    Above,
}

pub(super) fn section(
    section: &Section,
    address: &Address,
    pins: &Pins,
    named: Named,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = look::colors(cx).clone();
    // As wide as the section, so a list of rules in it spans to the board's right edge, where its rule ends.
    let content = holding(
        v_flex().flex_grow_1().items_start().gap(Space::XXLarge),
        nodes(&section.content, address, pins, window, cx),
    );
    let shows = with_notes(content.into_any_element(), address, pins, window, cx);
    let heading = v_flex()
        .child(set(&section.title, Canvas::Section, colors.text, window))
        .when_some(section.says.as_ref(), |drawn, says| {
            drawn.child(said(says, SAYS_WIDTH, &address.then(Step::Says), &colors, window).mt(Space::Small))
        });
    let rule = div().w_full().h(look::EDGE).bg(colors.edge);
    let drawn = match named {
        Named::Beside => {
            let heading = heading.flex_none().w(px(GUTTER)).pr(Space::XXLarge);
            v_flex().child(rule).child(h_flex().items_start().pt(Space::XLarge).child(heading).child(shows))
        }
        Named::Above => v_flex().child(rule).child(heading.pt(Space::XLarge).pb(Space::XXLarge)).child(shows),
    };
    placed(sized(drawn, section.sizing), section.sizing).into_any_element()
}

pub(super) fn group(group: &Group, address: &Address, pins: &Pins, window: &mut Window, cx: &mut App) -> AnyElement {
    let colors = look::colors(cx).clone();
    let content =
        holding(v_flex().mt(Space::Small).gap(Space::XLarge), nodes(&group.content, address, pins, window, cx));
    let drawn = v_flex()
        .child(set(&group.title, Canvas::Part, colors.text, window).mb(Space::XSmall))
        .when_some(group.says.as_ref(), |drawn, says| {
            drawn.child(said(says, SAYS_WIDTH, &address.then(Step::Says), &colors, window))
        })
        .child(with_notes(content.into_any_element(), address, pins, window, cx));
    placed(sized(drawn, group.sizing), group.sizing).into_any_element()
}

/// What a part shows, with the notes written straight in the board and pinned to what's in it in a column beside it.
pub(super) fn with_notes(shows: AnyElement, holder: &Address, pins: &Pins, window: &Window, cx: &App) -> AnyElement {
    let notes = pins.beside(holder);
    if notes.is_empty() {
        return shows;
    }
    let colors = look::colors(cx).clone();
    let tops = pins.placed.as_ref();
    let drawn: Vec<(Option<Address>, AnyElement)> = notes
        .iter()
        .map(|(address, note)| {
            let drawn = note_box(note, address, &colors, window);
            let drawn = match tops.and_then(|placed| placed.tops.get(address)) {
                Some(&top) => div().absolute().top(top).left(px(0.0)).child(drawn).into_any_element(),
                None => drawn,
            };
            (Some(address.clone()), drawn)
        })
        .collect();
    let width = notes.iter().map(|(_, note)| note_width(note)).fold(px(0.0), gpui_kit::Pixels::max);
    let column = v_flex().flex_none().w(width).gap(Space::Small);
    let column = match tops.and_then(|placed| placed.columns.get(holder)) {
        Some(&height) => column.relative().h(height),
        None => column,
    };
    let column = holding(column, drawn).into_any_element();
    let row = h_flex().flex_grow_1().items_start().gap(Space::XLarge);
    holding(row, vec![(None, shows), (Some(holder.then(Step::Notes)), column)]).into_any_element()
}

fn note_width(note: &Note) -> gpui_kit::Pixels {
    note.words.width.and_then(crate::model::Length::points).unwrap_or(px(NOTE_WIDTH))
}

pub(super) fn note_box(note: &Note, address: &Address, colors: &Colors, window: &Window) -> AnyElement {
    let words = SharedString::from(note.words.words.clone()).into_any_element();
    let drawn = wrapped(div(), &note.words, NOTE_WIDTH)
        .flex_none()
        .p(Space::Small)
        .bg(colors.raised)
        .rounded(Corner::Control.radius())
        .canvas(Canvas::Label, window)
        .text_color(colors.text);
    let sizing = Sizing { at: note.at, ..Sizing::default() };
    placed(holding(drawn, vec![(Some(address.then(Step::Words)), words)]), sizing).into_any_element()
}

/// To decide, from the board's questions, and Decided, from its decisions.
pub(super) fn rail(board: &Board, rail: Option<&Rail>, colors: &Colors, window: &Window) -> AnyElement {
    let questions = super::board::questions(board);
    let decisions = super::board::decisions(board);
    let to_decide = v_flex()
        .gap(Space::Small)
        .child(set("To decide", Canvas::Part, colors.text, window))
        .when(questions.is_empty(), |drawn| {
            drawn.child(set("Nothing is open.", Canvas::Prose, colors.text_muted, window))
        })
        .children(questions.iter().map(|question| set(&listed(question), Canvas::Prose, colors.text, window)));
    let decided = v_flex()
        .gap(Space::Medium)
        .child(set("Decided", Canvas::Part, colors.text, window))
        .when(decisions.is_empty(), |drawn| {
            drawn.child(set("Nothing has been decided here yet.", Canvas::Prose, colors.text_muted, window))
        })
        .children(decisions.iter().map(|decided| {
            v_flex()
                .gap(Space::XSmall)
                .when_some(decided.name.as_ref(), |entry, name| {
                    entry.child(set(name, Canvas::Headline, colors.text, window))
                })
                .child(set(&decided.words, Canvas::Prose, colors.text, window))
                .child(set(&decided.when, Canvas::Label, colors.text_faint, window))
        }));
    let sizing = rail.map_or_else(Sizing::default, |rail| rail.sizing);
    let drawn = v_flex()
        .flex_none()
        .w(px(RAIL_WIDTH))
        .p(Space::Large)
        .gap(Space::XLarge)
        .bg(colors.sidebar)
        .border_1()
        .border_color(colors.edge)
        .rounded(Corner::Card.radius())
        .child(to_decide)
        .child(decided);
    placed(sized(drawn, sizing), sizing).into_any_element()
}

/// By its ID and name, as the rail lists it and its own board is titled.
pub(super) fn listed(question: &Question) -> String {
    format!("{} · {}", question.id, question.title)
}

/// Words in one of the board's kinds of text.
pub(super) fn set(words: &str, kind: Canvas, ink: gpui_kit::Hsla, window: &Window) -> Div {
    div().canvas(kind, window).text_color(ink).child(SharedString::from(words.to_string()))
}
