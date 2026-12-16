use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Hsla, IntoElement as _, ParentElement as _, Styled, div};

use super::super::Undecided;
use super::actions::{line, painted};
use super::palette::Surfaces;
use crate::theme::{PRESSED, UNDER_POINTER};
use crate::{Button, ButtonKind, Colors, ControlSize, RowSize, colors, controls, list_row, list_rows, toggle};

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
    fn fill(self, kind: ButtonKind, s: &Surfaces, c: &Colors) -> Option<Hsla> {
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
        let s = Surfaces::from(c);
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
        let fill = state.fill(kind, &s, c);
        let action = if kind == ButtonKind::Main && matches!(state, ButtonState::Waiting) {
            action.bg(c.button).text_color(c.text_muted).border_color(c.control_edge)
        } else if kind == ButtonKind::Main && !matches!(state, ButtonState::Disabled) {
            painted(action, &s, fill.unwrap_or(s.main))
        } else {
            action.when_some(fill, Styled::bg)
        };
        let action = if matches!(state, ButtonState::Focus) {
            let mut edges = Vec::new();
            if kind == ButtonKind::Removes {
                // Separate two warm colours with a dark hairline inside the focus outline.
                edges.push(gpui_kit::BoxShadow { spread_radius: crate::EDGE * 2.0, ..line(s.on_light) });
            }
            edges.push(line(c.brand));
            Styled::shadow(action.border_color(c.brand), edges)
        } else {
            action
        };
        action.into_any_element()
    })
}

pub fn stop(size: ControlSize) -> Undecided {
    Undecided::new(move |window, cx| {
        let s = Surfaces::from(colors(cx));
        let stop = controls::stop_with("stop", size, s.on_main);
        painted(stop.drawn(window, cx), &s, s.main).into_any_element()
    })
}

impl Surfaces {
    pub(super) fn primary(&self, action: Button) -> Button {
        action.kit(|kit| painted(kit, self, self.main))
    }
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
    Undecided::new(move |window, cx| {
        let s = Surfaces::from(colors(cx));
        toggle("awake", matches!(value, ToggleValue::On))
            .accessibility_label("Keep computer awake")
            .off(matches!(state, Setting::Disabled))
            .sized(window)
            .color(s.checked)
            .into_any_element()
    })
}

pub fn checkbox_row(value: Choice, size: RowSize) -> Undecided {
    Undecided::new(move |window, cx| {
        let c = colors(cx);
        let s = Surfaces::from(c);
        let check = match value {
            Choice::Checked => list_rows::checkbox_on(s.checked, s.checked, Some(s.on_light), window),
            Choice::Clear => list_rows::checkbox(false, window, cx),
        };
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
