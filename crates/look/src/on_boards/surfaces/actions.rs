use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{IntoElement as _, ParentElement as _, Styled, div};

use super::super::Undecided;
use crate::colors::lc;
use crate::surfaces::line;
use crate::{ButtonKind, ControlSize, Input, Space, Type, Typeset as _, button, colors, hex};

/// Measure the same pair the button draws. Touch goes straight from rest to pressed.
pub fn action_values() -> Undecided {
    Undecided::new(|window, cx| {
        let c = colors(cx);
        let s = crate::surfaces(cx);
        let state = |name: &'static str, fill| {
            let control = button(name, ButtonKind::Main, ControlSize::Regular, "Create").drawn(window, cx);
            v_flex()
                .items_start()
                .gap(Space::Small)
                .child(div().child(name))
                .child(control.bg(fill))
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
        let row = |name: &'static str, wash: Strength, chosen: bool, focus: bool| {
            let check = list_rows::checkbox(chosen, window, cx);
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
