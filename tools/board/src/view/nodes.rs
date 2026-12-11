use gpui_kit::component::Icon as KitIcon;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Div, IntoElement as _, ParentElement as _, SharedString, Styled, Window, div, px};
use look::{Colors, IconSizing as _, Shaped, Space, Type, Typeset as _};

use super::measured::holding;
use super::parts::note_box;
use super::pins::Pins;
use super::screens::screen;
use crate::model::{
    Address, Align, BoxKind, Boxed, Flex, For, Justify, Length, Node, Said, Shape, ShapeKind, Sides, Sizing, Step,
    TextStyle,
};

/// The widest a sentence the board says runs, unless it's given a width.
pub(super) const SAYS_WIDTH: f32 = 720.0;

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
        Node::Box(boxed) => {
            let children = nodes(&boxed.children, address, pins, window, cx);
            holding(frame(boxed, window, cx), children).into_any_element()
        }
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
        Node::For(each) => drawn_for(each, address, pins, &colors, window),
        Node::Note(written) => note_box(written, address, &colors, window),
    }
}

/// Under the value's name, set as the board sets it, what `each` holds, built and drawn for the value.
fn drawn_for(each: &For, address: &Address, pins: &Pins, colors: &Colors, window: &Window) -> AnyElement {
    let (content, at, pins) = (each.content.clone(), address.clone(), pins.clone());
    let held = each.scope.around(Box::new(move |window, cx| {
        holding(div().flex().flex_col().items_start(), nodes(&content, &at, &pins, window, cx)).into_any_element()
    }));
    let mut name = each.name.clone();
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    let label = div().typeset(Type::Detail, window).text_color(colors.text_muted).child(name);
    div().flex().flex_col().items_start().gap(Space::Small).child(label).child(held).into_any_element()
}

/// A sentence the board says, in `Body` and `text_muted`, wrapped at its width or `widest`.
pub(super) fn said(says: &Said, widest: f32, address: &Address, colors: &Colors, window: &Window) -> Div {
    let words = SharedString::from(says.words.clone()).into_any_element();
    let drawn = wrapped(div(), says, widest).typeset(Type::Body, window).text_color(colors.text_muted);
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

/// A draft's box, laid out and drawn as it says, holding nothing yet.
pub(super) fn frame(boxed: &Boxed, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx).clone();
    let layout = boxed.layout;
    let drawn = match boxed.kind {
        BoxKind::Across => div().flex().flex_row().items_center(),
        BoxKind::Stack | BoxKind::Panel => div().flex().flex_col(),
        BoxKind::Grid(columns) => div().grid().grid_cols_max_content(columns).items_start(),
        BoxKind::Each => div().flex().flex_row().items_start(),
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
    let drawn = match style.kind {
        Some(Type::Code) => drawn.typeset_code(window, cx),
        Some(kind) => drawn.typeset(kind, window),
        None => drawn,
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
