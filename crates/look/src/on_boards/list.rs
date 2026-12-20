//! Hold the same file row in several states so they can be compared side by side.

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div};

use super::Undecided;
use crate::surfaces::line;
use crate::theme::{PRESSED, UNDER_POINTER};
use crate::{Corner, IconSize, IconSizing as _, RowSize, Shaped as _, colors, list_row};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowState {
    Rest,
    Hover,
    Pressed,
    Selected,
    Focus,
    Disabled,
}

pub fn row_sample(size: RowSize, state: RowState) -> Undecided {
    Undecided::new(move |window, cx| {
        let c = colors(cx);
        let disabled = state == RowState::Disabled;
        let file = Icon::new(IconName::File).sized(IconSize::Regular, window).text_color(if disabled {
            c.text_faint
        } else {
            c.text_muted
        });
        let row =
            list_row("file", size).chosen(state == RowState::Selected).off(disabled).child(file).child("model.rs");

        // The window can give only one row the pointer or keyboard focus at a time.
        div()
            .w_full()
            .corners(Corner::Control)
            .text_color(if disabled { c.text_faint } else { c.text })
            .when(state == RowState::Hover, |r| r.bg(UNDER_POINTER.of(c.text)))
            .when(state == RowState::Pressed, |r| r.bg(PRESSED.of(c.text)))
            .when(state == RowState::Focus, |r| r.shadow(vec![line(c.brand)]))
            .child(row)
            .into_any_element()
    })
}
