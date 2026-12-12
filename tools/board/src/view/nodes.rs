use gpui_kit::component::{Icon as KitIcon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Div, IntoElement as _, ParentElement as _, SharedString, Styled, Window, div, px};
use look::{Colors, IconSizing as _, Shaped, Space, Type, Typeset as _};

use super::canvas::{Canvas, MEASURE, OnCanvas as _};
use super::each::grids;
use super::measured::holding;
use super::parts::note_box;
use super::pins::Pins;
use super::screens::screen;
use crate::model::{
    Address, Align, BoxKind, Boxed, Build, Flex, Justify, Length, Node, Said, Scope, Shape, ShapeKind, Sides, Sizing,
    Step, TextStyle,
};

/// The widest a sentence the board says runs, unless it's given a width.
pub(super) const SAYS_WIDTH: f32 = MEASURE;

/// Each node, with the address it's measured by.
pub(super) fn nodes(
    nodes: &[Node],
    at: &Address,
    pins: &Pins,
    window: &mut Window,
    cx: &mut App,
) -> Vec<(Option<Address>, AnyElement)> {
    nodes
        .iter()
        .enumerate()
        .map(|(index, each)| {
            let address = at.then(Step::Node(index));
            let drawn = node(each, &address, pins, window, cx);
            (Some(address), drawn)
        })
        .collect()
}

pub(super) fn node(node: &Node, address: &Address, pins: &Pins, window: &mut Window, cx: &mut App) -> AnyElement {
    let colors = look::colors(cx).clone();
    match node {
        Node::Says(says) => said(says, SAYS_WIDTH, address, &colors, window).into_any_element(),
        Node::Group(group) => super::parts::group(group, address, pins, window, cx),
        Node::Screen(each) => screen(each, window, cx),
        Node::Box(boxed) => match boxed.kind {
            BoxKind::Rule => rule(boxed, address, pins, window, cx),
            BoxKind::Each { columns, rows } => {
                let children = nodes(&boxed.children, address, pins, window, cx);
                let children = grids(&boxed.children, children, (columns, rows), boxed.layout.gap, &colors, window);
                holding(frame(boxed, window, cx), children).into_any_element()
            }
            BoxKind::Stack if a_list(boxed) => {
                let drawn = frame(boxed, window, cx).self_stretch();
                holding(drawn, nodes(&boxed.children, address, pins, window, cx)).into_any_element()
            }
            // Its gap is between its columns, and its rows meet, each over its line, as a stack's do.
            BoxKind::Grid(_) if a_list(boxed) => {
                let drawn = frame(boxed, window, cx).gap_y(px(0.0));
                holding(drawn, nodes(&boxed.children, address, pins, window, cx)).into_any_element()
            }
            BoxKind::Across | BoxKind::Stack | BoxKind::Panel | BoxKind::Grid(_) => {
                holding(frame(boxed, window, cx), nodes(&boxed.children, address, pins, window, cx)).into_any_element()
            }
        },
        Node::Text(text) => {
            let words = SharedString::from(text.words.clone()).into_any_element();
            let drawn = placed(styled(sized(div(), text.sizing), text.style, window, cx), text.sizing);
            holding(drawn, vec![(Some(address.then(Step::Words)), words)]).into_any_element()
        }
        Node::Icon(icon) => {
            let drawn = KitIcon::new(icon.name).sized(icon.size, window);
            match icon.ink {
                Some(ink) => drawn.text_color(ink.of(&colors)).into_any_element(),
                None => drawn.into_any_element(),
            }
        }
        Node::Shape(shape) => self::shape(shape, &colors, window),
        Node::Mark(mark) => look::mark(mark.signal, mark.work, mark.size, cx).into_any_element(),
        Node::Words(words) => SharedString::from(words.clone()).into_any_element(),
        Node::Component(component) => {
            let children =
                nodes(&component.children, address, pins, window, cx).into_iter().map(|(_, drawn)| drawn).collect();
            component.draw.drawn(children)
        }
        Node::For(each) => {
            let (content, at, pins) = (each.content.clone(), address.clone(), pins.clone());
            let build: Build = Box::new(move |window, cx| {
                holding(div().flex().flex_col().items_start(), nodes(&content, &at, &pins, window, cx))
                    .into_any_element()
            });
            Scope::all_around(each.scopes.clone(), build)(window, cx)
        }
        Node::Note(written) => note_box(written, address, &colors, window),
    }
}

/// How wide a rule's headline is, and its explanation beside it, so they line up down a board. A rule's picture
/// starts where its explanation would.
const HEADLINE: f32 = 280.0;
const EXPLANATION: f32 = 680.0;

/// A stack or a grid of rules: a list. A stack of them spans what holds it, so its lines end where the section's rule
/// does, as every other list's do, however wide its pictures.
fn a_list(boxed: &Boxed) -> bool {
    !boxed.children.is_empty()
        && boxed.children.iter().all(|child| matches!(child, Node::Box(rule) if rule.kind == BoxKind::Rule))
}

/// A rule: a row over a line, with its headline and its explanation beside it. With a picture, its headline and
/// explanation are in the headline's column, one over the other, and its pictures start where an explanation would,
/// their top level with the headline's. So every rule's words and pictures start at the same two edges, and a list of
/// rules reads as one, whichever have pictures.
fn rule(boxed: &Boxed, at: &Address, pins: &Pins, window: &mut Window, cx: &mut App) -> AnyElement {
    let colors = look::colors(cx).clone();
    let mut drawn = nodes(&boxed.children, at, pins, window, cx).into_iter();
    let (Some(headline), Some(explanation)) = (drawn.next(), drawn.next()) else { return div().into_any_element() };
    let pictures: Vec<_> = drawn.collect();
    let row = h_flex()
        .self_stretch()
        .min_w(px(HEADLINE + EXPLANATION) + Space::XLarge.size())
        .items_start()
        .gap(Space::XLarge)
        .py(Space::Large)
        .border_b_1()
        .border_color(colors.edge);
    if pictures.is_empty() {
        return row
            .child(holding(div().flex_none().w(px(HEADLINE)), vec![headline]))
            .child(holding(div().flex_none().w(px(EXPLANATION)), vec![explanation]))
            .into_any_element();
    }
    let words = v_flex()
        .flex_none()
        .w(px(HEADLINE))
        .gap(Space::XSmall)
        .child(holding(div(), vec![headline]))
        .child(holding(div(), vec![explanation]));
    let pictures = holding(v_flex().items_start().gap(Space::Large), pictures);
    row.child(words).child(pictures).into_any_element()
}

/// A sentence the board says, in its own prose and `text_muted`, wrapped at its width or `widest`.
pub(super) fn said(says: &Said, widest: f32, address: &Address, colors: &Colors, window: &Window) -> Div {
    let words = SharedString::from(says.words.clone()).into_any_element();
    let drawn = wrapped(div(), says, widest).canvas(Canvas::Prose, window).text_color(colors.text_muted);
    holding(drawn, vec![(Some(address.then(Step::Words)), words)])
}

/// Wrapping at the width it's given, or `widest`.
pub(super) fn wrapped(drawn: Div, says: &Said, widest: f32) -> Div {
    let width = says.width.and_then(Length::points).unwrap_or(px(widest));
    match says.width {
        Some(Length::Fill) => drawn.w_full(),
        _ => drawn.max_w(width),
    }
}

/// A layout box, laid out and drawn as it says, holding nothing yet.
pub(super) fn frame(boxed: &Boxed, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx).clone();
    let layout = boxed.layout;
    let drawn = match boxed.kind {
        BoxKind::Across => div().flex().flex_row().items_center(),
        // A rule is laid out by `rule`, not here.
        BoxKind::Stack | BoxKind::Panel | BoxKind::Rule => div().flex().flex_col(),
        BoxKind::Grid(columns) => div().grid().grid_cols_max_content(columns).items_start(),
        // Its grids, one under another, each laid out as `grids` lays it out.
        BoxKind::Each { .. } => div().flex().flex_col().items_start(),
    };
    let drawn = match layout.align {
        Some(Align::Start) => drawn.items_start(),
        Some(Align::Center) => drawn.items_center(),
        Some(Align::End) => drawn.items_end(),
        Some(Align::Stretch) => drawn.items_stretch(),
        None => drawn,
    };
    let drawn = match layout.justify {
        Some(Justify::Start) => drawn.justify_start(),
        Some(Justify::Center) => drawn.justify_center(),
        Some(Justify::End) => drawn.justify_end(),
        Some(Justify::Between) => drawn.justify_between(),
        None => drawn,
    };
    let surface = boxed.surface;
    let drawn = drawn
        .when_some(layout.gap, Styled::gap)
        .when_some(layout.pad_x, Styled::px)
        .when_some(layout.pad_y, Styled::py)
        .when_some(surface.fill, |drawn, fill| {
            let fill = fill.of(&colors);
            drawn.bg(surface.strength.map_or(fill, |strength| strength.of(fill)))
        })
        .when_some(surface.corner, Shaped::corners)
        .when_some(surface.edge, |drawn, edge| {
            let drawn = match edge.sides {
                Sides::All => drawn.border_1(),
                Sides::Top => drawn.border_t_1(),
                Sides::Bottom => drawn.border_b_1(),
                Sides::Left => drawn.border_l_1(),
                Sides::Right => drawn.border_r_1(),
            };
            drawn.border_color(edge.color.of(&colors))
        });
    placed(styled(sized(drawn, boxed.sizing), boxed.text, window, cx), boxed.sizing)
}

pub(super) fn sized<S: Styled + gpui_kit::prelude::FluentBuilder>(drawn: S, sizing: Sizing) -> S {
    let drawn = match sizing.width {
        Some(Length::Fill) => drawn.w_full(),
        Some(length) => drawn.when_some(length.points(), Styled::w),
        None => drawn,
    };
    let drawn = match sizing.height {
        Some(Length::Fill) => drawn.h_full(),
        Some(length) => drawn.when_some(length.points(), Styled::h),
        None => drawn,
    };
    match sizing.flex {
        Some(Flex::None) => drawn.flex_none(),
        Some(Flex::Grow) => drawn.flex_1(),
        None => drawn,
    }
}

/// Out of the flow at its point, from the top left of what it's in, when it's placed at one.
pub(super) fn placed<S: Styled>(drawn: S, sizing: Sizing) -> S {
    match sizing.at {
        Some(at) => drawn.absolute().left(px(f32::from(at.x))).top(px(f32::from(at.y))),
        None => drawn,
    }
}

/// Code is set in the theme's font, which `look` sets apart from the other kinds of text.
fn styled<S: Styled>(drawn: S, style: TextStyle, window: &Window, cx: &App) -> S {
    let drawn = match (style.canvas, style.kind) {
        (Some(canvas), _) => drawn.canvas(canvas, window),
        (None, Some(Type::Code)) => drawn.typeset_code(window, cx),
        (None, Some(kind)) => drawn.typeset(kind, window),
        (None, None) => drawn,
    };
    let drawn = match style.ink {
        Some(ink) => drawn.text_color(ink.of(look::colors(cx))),
        None => drawn,
    };
    if style.emphasis { drawn.emphasis() } else { drawn }
}

fn shape(shape: &Shape, colors: &Colors, window: &Window) -> AnyElement {
    let ink = shape.ink.of(colors);
    match shape.kind {
        ShapeKind::Circle(size) => div().flex_none().size(size.size(window)).rounded_full().bg(ink),
        ShapeKind::Square(size) => div().flex_none().size(size.size(window)).bg(ink),
        ShapeKind::Rule => div().flex_none().w_full().h(look::EDGE).bg(ink),
    }
    .into_any_element()
}
