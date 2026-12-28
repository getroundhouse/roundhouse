use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Hsla, IntoElement as _, ParentElement as _, Styled, div};

use super::super::Undecided;
use crate::theme::{PRESSED, UNDER_POINTER};
use crate::{ButtonKind, Colors, ControlSize, RowSize, Surfaces, colors, controls, list_row, list_rows, toggle};

#[derive(Clone, Copy, Debug)]
pub enum ButtonState {
    Rest,
    Hover,
    Pressed,
    Focus,
    Selected,
    Disabled,
    Waiting,
}

impl ButtonState {
    /// A held pointer can't be over every copy at once. Take the fills from the same pairs as the live controls.
    pub(in crate::on_boards) fn fill(self, kind: ButtonKind, s: &Surfaces, c: &Colors) -> Option<Hsla> {
        let (over, down) = match kind {
            ButtonKind::Main => (s.main_hover, s.main_pressed),
            ButtonKind::Removes => controls::filled_states(c.error, c),
            ButtonKind::Edged => (c.raised_hover, c.raised_pressed),
            ButtonKind::Outlined | ButtonKind::Borderless | ButtonKind::Quiet | ButtonKind::Faint => {
                (UNDER_POINTER.of(c.text), PRESSED.of(c.text))
            }
        };
        match self {
            Self::Hover => Some(over),
            Self::Pressed => Some(down),
            Self::Selected if matches!(kind, ButtonKind::Main | ButtonKind::Removes) => Some(down),
            Self::Rest | Self::Focus | Self::Selected | Self::Disabled | Self::Waiting => None,
        }
    }
}

pub fn button_sample(kind: ButtonKind, size: ControlSize, state: ButtonState) -> Undecided {
    Undecided::new(move |window, cx| {
        let c = colors(cx);
        let s = crate::surfaces(cx);
        let title = match kind {
            ButtonKind::Main => "Save",
            ButtonKind::Borderless => "Open",
            ButtonKind::Quiet => "Filter",
            ButtonKind::Faint => "Help",
            ButtonKind::Outlined => "Review",
            ButtonKind::Edged => "Cancel",
            ButtonKind::Removes => "Remove",
        };
        let action = crate::button(title, kind, size, title)
            .off(matches!(state, ButtonState::Disabled))
            .waiting(matches!(state, ButtonState::Waiting))
            .on(matches!(state, ButtonState::Selected))
            .drawn(window, cx);
        let action = action.when_some(state.fill(kind, s, c), Styled::bg);
        let action = action.when(matches!(state, ButtonState::Focus), |action| kind.focused(action, c));
        action.into_any_element()
    })
}

pub fn status_action(size: ControlSize, state: ButtonState) -> Undecided {
    use gpui_kit::assets::IconName;

    Undecided::new(move |window, cx| {
        let c = colors(cx);
        let kind = ButtonKind::Borderless;
        let action =
            crate::pending_action("approval", size, "Waiting for approval", IconName::ArrowUpRight, window, cx)
                .drawn(window, cx)
                .when_some(state.fill(kind, crate::surfaces(cx), c), Styled::bg);
        action.when(matches!(state, ButtonState::Focus), |action| kind.focused(action, c)).into_any_element()
    })
}

pub fn stop(size: ControlSize) -> Undecided {
    Undecided::new(move |_, cx| crate::stop_button("stop", size, cx).into_any_element())
}

#[derive(Clone, Copy, Debug)]
pub enum Choice {
    Clear,
    Checked,
}

#[derive(Clone, Copy, Debug)]
pub enum Setting {
    Available,
    Disabled,
}

#[derive(Clone, Copy, Debug)]
pub enum ToggleValue {
    Off,
    On,
}

pub fn toggle_sample(value: ToggleValue, state: Setting) -> Undecided {
    Undecided::new(move |_, _| {
        toggle("awake", matches!(value, ToggleValue::On))
            .accessibility_label("Keep computer awake")
            .off(matches!(state, Setting::Disabled))
            .into_any_element()
    })
}

pub fn checkbox_row(value: Choice, size: RowSize) -> Undecided {
    Undecided::new(move |window, cx| {
        let c = colors(cx);
        let check = list_rows::checkbox(matches!(value, Choice::Checked), window, cx);
        div()
            .w_full()
            .text_color(c.text)
            .child(list_row("docs", size).child(check).child("Documentation"))
            .into_any_element()
    })
}

#[derive(Clone, Copy, Debug)]
pub enum Segment {
    First,
    Second,
}

pub fn switch_sample(kind: crate::SwitchKind, selection: Segment, icons: bool) -> crate::Switch {
    use gpui_kit::assets::IconName;
    let first = matches!(selection, Segment::First);
    let switch = crate::switch(kind);
    if icons {
        switch.icon("left", IconName::PanelLeft, "Left", first, |_, _| {}).icon(
            "right",
            IconName::PanelRight,
            "Right",
            !first,
            |_, _| {},
        )
    } else {
        switch.words("before", "Before", first, |_, _| {}).words("after", "After", !first, |_, _| {})
    }
}
