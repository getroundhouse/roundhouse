//! A question, set out as a board is: its options as it says, or as a grid's columns where each shows one `each` of the
//! same list, and the one recommended under them.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, IntoElement as _, ParentElement as _, SharedString, Styled as _, Window, div, px,
};
use look::{Colors, Corner, Space};

use super::canvas::{Canvas, OnCanvas as _};
use super::each::label;
use super::measured::{holding, holding_spans};
use super::nodes::{SAYS_WIDTH, node, nodes, placed, said, sized, wrapped};
use super::parts::{listed, set, with_notes};
use super::pins::Pins;
use crate::model::{Address, Arrange, Board, Choice, Node, Question, Said, Step, options_as_columns};

/// The least an option is wide, and where its cost wraps unless the option or the cost is given a width.
const OPTION_WIDTH: f32 = 360.0;

/// Set out as a board is, with its options as it says and the one recommended under them.
pub(super) fn question(
    question: &Question,
    address: &Address,
    pins: &Pins,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = look::colors(cx).clone();
    let set_out = match options_as_columns(question) {
        Some(rows) => as_columns(question, &rows, None, address, pins, window, cx),
        None => set_out(question, address, pins, window, cx),
    };
    let recommendation = question.recommend.as_ref().map(|recommend| {
        let index = question.options.iter().position(|choice| choice.id == recommend.option).unwrap_or_default();
        v_flex()
            .child(set(&format!("Recommended: {}", letter(index)), Canvas::Headline, colors.text, window))
            .child(said(&recommend.why, SAYS_WIDTH, &address.then(Step::Recommend), &colors, window))
    });
    let mut held = nodes(&question.content, address, pins, window, cx);
    held.push((None, set_out));
    held.extend(recommendation.map(|drawn| (None, drawn.into_any_element())));
    let shows = holding(v_flex().gap(Space::XLarge), held);
    let drawn = v_flex()
        .flex_none()
        .p(Space::XLarge)
        .gap(Space::XLarge)
        .bg(colors.pane)
        .child(set(&listed(question), Canvas::Section, colors.text, window))
        .when_some(question.says.as_ref(), |drawn, says| {
            drawn.child(said(says, SAYS_WIDTH, &address.then(Step::Says), &colors, window))
        })
        .child(with_notes(shows.into_any_element(), address, pins, window, cx));
    placed(sized(drawn, question.sizing), question.sizing).into_any_element()
}

/// Each option, lettered and marked, set out as the question says.
fn set_out(question: &Question, address: &Address, pins: &Pins, window: &mut Window, cx: &mut App) -> AnyElement {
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
    holding(set_out, options).into_any_element()
}

/// The options as a grid's columns, each under its name and with its cost at its foot, and a row for each of `rows`,
/// the values each option's `each` is drawn for, named at its left. So each option is beside the others for each value,
/// at the same top. Each option is measured as its column, and its `each` as its copies. `only` is the one option
/// drawn, when it's drawn alone.
fn as_columns(
    question: &Question,
    rows: &[String],
    only: Option<usize>,
    address: &Address,
    pins: &Pins,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = look::colors(cx).clone();
    let recommended = question.recommend.as_ref().map(|recommend| &recommend.option);
    let shown: Vec<(usize, &Choice)> =
        question.options.iter().enumerate().filter(|&(index, _)| only.is_none_or(|only| only == index)).collect();
    let mut cells: Vec<(Option<Address>, AnyElement)> = vec![(None, div().into_any_element())];
    // Each option's column, and its `each`'s copies, by the cells they're drawn in.
    let mut columns: Vec<(Address, Vec<usize>)> = Vec::new();
    let mut copies: Vec<(Address, Vec<usize>)> = Vec::new();
    for &(index, choice) in &shown {
        let option = address.then(Step::Option(index));
        columns.push((option.clone(), vec![cells.len()]));
        copies.push((option.then(Step::Node(0)), Vec::new()));
        let name = name(choice, letter(index), recommended == Some(&choice.id), &colors, window);
        let name =
            if choice.sizing.width.is_none() { name.min_w(px(OPTION_WIDTH)) } else { sized(name, choice.sizing) };
        cells.push((None, name.into_any_element()));
    }
    for (row, value) in rows.iter().enumerate() {
        // As far down as the copies' tops, inside their panels.
        cells.push((None, label(value, &colors, window).pt(Space::Medium).into_any_element()));
        for (column, &(_, choice)) in shown.iter().enumerate() {
            let at = copies[column].0.then(Step::Node(row));
            let panel = v_flex().items_start().p(Space::Medium).bg(colors.sidebar).rounded(Corner::Control.radius());
            let copy = copy_of(choice, row).map(|copy| (Some(at.clone()), node(copy, &at, pins, window, cx)));
            columns[column].1.push(cells.len());
            copies[column].1.push(cells.len());
            cells.push((None, holding(panel, copy.into_iter().collect()).into_any_element()));
        }
    }
    cells.push((None, div().into_any_element()));
    for (column, &(_, choice)) in shown.iter().enumerate() {
        let widest = choice.sizing.width.and_then(crate::model::Length::points).map_or(OPTION_WIDTH, f32::from);
        let cost = choice.cost.as_ref().map(|cost| cost_line(cost, widest, &columns[column].0, &colors, window));
        columns[column].1.push(cells.len());
        cells.push((None, cost.unwrap_or_else(div).into_any_element()));
    }
    let across = u16::try_from(shown.len() + 1).unwrap_or(u16::MAX);
    let laid = div().grid().grid_cols_max_content(across).items_stretch().gap_x(Space::XLarge).gap_y(Space::Small);
    holding_spans(laid, cells, columns.into_iter().chain(copies).collect()).into_any_element()
}

/// The copy of what an option's `each` draws for the value of row `row`.
fn copy_of(choice: &Choice, row: usize) -> Option<&Node> {
    let Some(Node::Box(drawn)) = choice.content.first() else { return None };
    drawn.children.get(row)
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
        Some((question, index))
    });
    let Some((question, index)) = asked else { return option(choice, letter(0), false, address, pins, window, cx) };
    // Its column, with the rows' names, where its question's options are a grid's columns.
    if let (Some(rows), Some(asking)) = (options_as_columns(question), address.parent()) {
        return as_columns(question, &rows, Some(index), &asking, pins, window, cx);
    }
    let recommended = question.recommend.as_ref().is_some_and(|recommend| recommend.option == choice.id);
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
    let name = name(choice, letter, recommended, &colors, window);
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

/// Its letter and title, and whether it's recommended.
fn name(choice: &Choice, letter: char, recommended: bool, colors: &Colors, window: &Window) -> Div {
    h_flex()
        .gap(Space::Small)
        .child(set(&format!("{letter} · {}", choice.title), Canvas::Headline, colors.text, window))
        .when(recommended, |line| line.child(set("Recommended", Canvas::Label, colors.current, window)))
}

fn cost_line(cost: &Said, widest: f32, address: &Address, colors: &Colors, window: &Window) -> Div {
    let words = SharedString::from(cost.words.clone()).into_any_element();
    let drawn = wrapped(div(), cost, widest).canvas(Canvas::Label, window).text_color(colors.text_muted);
    holding(drawn, vec![(Some(address.then(Step::Cost).then(Step::Words)), words)])
}
