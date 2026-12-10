//! The board's own parts, each laid out and drawn in `look`'s values.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px};
use look::{Colors, Corner, Space, Type, Typeset as _};

use super::measured::holding;
use super::nodes::{SAYS_WIDTH, nodes, placed, said, sized, wrapped};
use super::pins::Pins;
use crate::model::{Address, Arrange, Board, Choice, Group, Note, Question, Rail, Said, Section, Sizing, Status, Step};

const STATUS_HEIGHT: f32 = 20.0;
/// A note's widest, unless it's given a width.
pub(super) const NOTE_WIDTH: f32 = 240.0;
/// The least an option is wide, and where its cost wraps unless the option or the cost is given a width.
const OPTION_WIDTH: f32 = 360.0;
/// The rail's, unless it's given a width.
const RAIL_WIDTH: f32 = 320.0;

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
        .typeset(Type::Detail, window)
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
        .child(words(&board.title, Type::PageTitle, colors.text, window).mt(Space::Small))
        .when_some(board.says.as_ref(), |head, says| {
            head.child(said(says, SAYS_WIDTH, &address.then(Step::Says), colors, window).mt(Space::XSmall))
        })
        .into_any_element()
}

pub(super) fn section(
    section: &Section,
    address: &Address,
    pins: &Pins,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = look::colors(cx).clone();
    let content = holding(v_flex().gap(Space::XLarge), nodes(&section.content, address, pins, window, cx));
    let shows = with_notes(content.into_any_element(), address, pins, window, cx);
    let drawn = v_flex()
        .child(div().w_full().h(look::EDGE).bg(colors.edge))
        .child(words(&section.title, Type::Heading, colors.text, window).mt(Space::Medium))
        .when_some(section.says.as_ref(), |drawn, says| {
            drawn.child(said(says, SAYS_WIDTH, &address.then(Step::Says), &colors, window).mt(Space::XSmall))
        })
        .child(div().mt(Space::Medium).child(shows));
    placed(sized(drawn, section.sizing), section.sizing).into_any_element()
}

pub(super) fn group(group: &Group, address: &Address, pins: &Pins, window: &mut Window, cx: &mut App) -> AnyElement {
    let colors = look::colors(cx).clone();
    let content =
        holding(v_flex().mt(Space::Small).gap(Space::XLarge), nodes(&group.content, address, pins, window, cx));
    let drawn = v_flex()
        .child(words(&group.title, Type::Body, colors.text, window).emphasis())
        .when_some(group.says.as_ref(), |drawn, says| {
            drawn.child(said(says, SAYS_WIDTH, &address.then(Step::Says), &colors, window))
        })
        .child(with_notes(content.into_any_element(), address, pins, window, cx));
    placed(sized(drawn, group.sizing), group.sizing).into_any_element()
}

/// What a part shows, with the notes written straight in the board and pinned to what's in it in a column beside it.
fn with_notes(shows: AnyElement, holder: &Address, pins: &Pins, window: &Window, cx: &App) -> AnyElement {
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
    holding(h_flex().items_start().gap(Space::XLarge), vec![(None, shows), (Some(holder.then(Step::Notes)), column)])
        .into_any_element()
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
        .typeset(Type::Detail, window)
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
        .child(words("To decide", Type::Heading, colors.text, window))
        .when(questions.is_empty(), |drawn| {
            drawn.child(words("Nothing is open.", Type::Body, colors.text_muted, window))
        })
        .children(questions.iter().map(|question| words(&listed(question), Type::Body, colors.text, window)));
    let decided = v_flex()
        .gap(Space::Medium)
        .child(words("Decided", Type::Heading, colors.text, window))
        .when(decisions.is_empty(), |drawn| {
            drawn.child(words("Nothing has been decided here yet.", Type::Body, colors.text_muted, window))
        })
        .children(decisions.iter().map(|decided| {
            v_flex()
                .gap(Space::XSmall)
                .when_some(decided.name.as_ref(), |entry, name| {
                    entry.child(words(name, Type::Body, colors.text, window).emphasis())
                })
                .child(words(&decided.words, Type::Body, colors.text, window))
                .child(words(&decided.when, Type::Detail, colors.text_faint, window))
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
fn listed(question: &Question) -> String {
    format!("{} · {}", question.id, question.title)
}

/// Set out as a board is, with its options as it says and the one recommended under them.
pub(super) fn question(
    question: &Question,
    address: &Address,
    pins: &Pins,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = look::colors(cx).clone();
    let recommended = question.recommend.as_ref().map(|recommend| &recommend.option);
    let options: Vec<(Option<Address>, AnyElement)> = question
        .options
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            let at = address.then(Step::Option(index));
            let drawn = option(choice, letter(index), recommended == Some(&choice.id), &at, pins, window, cx);
            (Some(at), drawn)
        })
        .collect();
    let set_out = match question.arrange {
        Arrange::Stack => v_flex().gap(Space::XLarge),
        Arrange::Across => h_flex().items_start().gap(Space::XLarge),
        Arrange::Grid(columns) => div().grid().grid_cols_max_content(columns).items_start().gap(Space::XLarge),
    };
    let recommendation = question.recommend.as_ref().map(|recommend| {
        let index = question.options.iter().position(|choice| choice.id == recommend.option).unwrap_or_default();
        v_flex()
            .child(words(&format!("Recommended: {}", letter(index)), Type::Body, colors.text, window).emphasis())
            .child(said(&recommend.why, SAYS_WIDTH, &address.then(Step::Recommend), &colors, window))
    });
    let mut held = nodes(&question.content, address, pins, window, cx);
    held.push((None, holding(set_out, options).into_any_element()));
    held.extend(recommendation.map(|drawn| (None, drawn.into_any_element())));
    let shows = holding(v_flex().gap(Space::XLarge), held);
    let drawn = v_flex()
        .flex_none()
        .p(Space::XLarge)
        .gap(Space::XLarge)
        .bg(colors.pane)
        .child(words(&listed(question), Type::PageTitle, colors.text, window))
        .when_some(question.says.as_ref(), |drawn, says| {
            drawn.child(said(says, SAYS_WIDTH, &address.then(Step::Says), &colors, window))
        })
        .child(with_notes(shows.into_any_element(), address, pins, window, cx));
    placed(sized(drawn, question.sizing), question.sizing).into_any_element()
}

/// An option drawn alone, lettered and marked as its question has it.
pub(super) fn option_alone(
    board: &Board,
    choice: &Choice,
    address: &Address,
    pins: &Pins,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let questions = super::board::questions(board);
    let asked = questions.iter().find_map(|question| {
        let index = question.options.iter().position(|each| each.id == choice.id)?;
        let recommended = question.recommend.as_ref().is_some_and(|recommend| recommend.option == choice.id);
        Some((index, recommended))
    });
    let (index, recommended) = asked.unwrap_or((0, false));
    option(choice, letter(index), recommended, address, pins, window, cx)
}

/// `A` for the first option, `B` for the next, and on.
fn letter(index: usize) -> char {
    char::from(b'A' + u8::try_from(index % 26).unwrap_or_default())
}

fn option(
    choice: &Choice,
    letter: char,
    recommended: bool,
    address: &Address,
    pins: &Pins,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = look::colors(cx).clone();
    let name = h_flex()
        .gap(Space::Small)
        .child(words(&format!("{letter} · {}", choice.title), Type::Body, colors.text, window).emphasis())
        .when(recommended, |line| line.child(words("Recommended", Type::Detail, colors.current, window)));
    let shows = holding(
        v_flex().p(Space::Medium).bg(colors.sidebar).rounded(Corner::Control.radius()).gap(Space::XLarge),
        nodes(&choice.content, address, pins, window, cx),
    );
    // A cost wraps at the option's width, when it's given one, and otherwise at the least an option is wide.
    let widest = choice.sizing.width.and_then(crate::model::Length::points).map_or(OPTION_WIDTH, f32::from);
    let drawn = v_flex()
        .when(choice.sizing.width.is_none(), |drawn| drawn.min_w(px(OPTION_WIDTH)))
        .gap(Space::Small)
        .child(name)
        .child(with_notes(shows.into_any_element(), address, pins, window, cx))
        .when_some(choice.cost.as_ref(), |drawn, cost| drawn.child(cost_line(cost, widest, address, &colors, window)));
    sized(drawn, choice.sizing).into_any_element()
}

fn cost_line(cost: &Said, widest: f32, address: &Address, colors: &Colors, window: &Window) -> Div {
    let words = SharedString::from(cost.words.clone()).into_any_element();
    let drawn = wrapped(div(), cost, widest).typeset(Type::Detail, window).text_color(colors.text_muted);
    holding(drawn, vec![(Some(address.then(Step::Cost).then(Step::Words)), words)])
}

pub(super) fn words(words: &str, kind: Type, ink: gpui_kit::Hsla, window: &Window) -> Div {
    div().typeset(kind, window).text_color(ink).child(SharedString::from(words.to_string()))
}
