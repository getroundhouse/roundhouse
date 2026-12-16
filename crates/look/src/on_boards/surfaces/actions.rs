use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{BoxShadow, Hsla, IntoElement as _, ParentElement as _, Styled, div, point, px};

use super::super::Undecided;
use super::palette::Surfaces;
use crate::colors::lc;
use crate::{Button, ButtonKind, ControlSize, EDGE, Input, Space, Type, Typeset as _, button, colors, hex};

/// A line inside the existing shape, so words and square icons keep the same room.
pub(super) fn line(color: Hsla) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: EDGE, inset: true }
}

pub(super) fn painted<B: Styled>(action: B, s: &Surfaces, fill: Hsla) -> B {
    action.bg(fill).text_color(s.on_main).emphasis().shadow(vec![line(s.main_edge)])
}

pub fn main_action(action: Button) -> Undecided {
    Undecided::new(move |window, cx| {
        let s = Surfaces::from(colors(cx));
        s.primary(action).drawn(window, cx).into_any_element()
    })
}

/// Measure the same pair the button draws. Touch goes straight from rest to pressed.
pub fn action_values() -> Undecided {
    Undecided::new(|window, cx| {
        let c = colors(cx);
        let s = Surfaces::from(c);
        let state = |name: &'static str, fill| {
            let control = button(name, ButtonKind::Main, ControlSize::Regular, "Create").drawn(window, cx);
            v_flex()
                .items_start()
                .gap(Space::Small)
                .child(div().child(name))
                .child(painted(control, &s, fill))
                .child(div().text_color(c.text_muted).child(hex(fill)))
                .child(div().text_color(c.text_muted).child(format!("Lc {:.1}", lc(s.on_main, fill))))
        };
        let hover = (Input::of(window) == Input::Pointer).then(|| state("Hover", s.main_hover));
        h_flex()
            .typeset(Type::Detail, window)
            .text_color(c.text)
            .gap(Space::Large)
            .child(state("Rest", s.main))
            .children(hover)
            .child(state("Pressed", s.main_pressed))
            .into_any_element()
    })
}

/// A held state behind a real row. The focus line and the check remain independent of its wash.
pub fn choice_values() -> Undecided {
    use gpui_kit::prelude::FluentBuilder as _;

    use crate::theme::{CHOSEN, PRESSED, UNDER_POINTER};
    use crate::{Corner, RowSize, Shaped as _, Strength, list_row, list_rows};

    Undecided::new(|window, cx| {
        let c = colors(cx);
        let s = Surfaces::from(c);
        let row = |name: &'static str, wash: Strength, chosen: bool, focus: bool| {
            let check = if chosen {
                list_rows::checkbox_on(s.checked, s.checked, Some(s.on_light), window)
            } else {
                list_rows::checkbox(false, window, cx)
            };
            div()
                .corners(Corner::Control)
                .bg(wash.of(c.text))
                .when(focus, |row| row.shadow(vec![line(c.brand)]))
                .child(list_row(name, RowSize::Regular).child(check).child(name))
        };
        let pointer = Input::of(window) == Input::Pointer;
        v_flex()
            .w_full()
            .gap(Space::XSmall)
            .text_color(c.text)
            .children(pointer.then(|| row("Under the pointer", UNDER_POINTER, false, false)))
            .child(row("Chosen", CHOSEN, true, false))
            .child(row("Pressed", PRESSED, true, false))
            .children(pointer.then(|| row("Chosen with keyboard focus", CHOSEN, true, true)))
            .into_any_element()
    })
}
