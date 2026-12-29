//! Feedback that fits in the control where the person can act.

use gpui_kit::component::input::InputState;
use gpui_kit::{AppContext as _, IntoElement as _};

use super::Undecided;
use crate::{ControlSize, Field, FieldKind, FieldNote};

fn example(
    label: &'static str,
    value: &'static str,
    caret: usize,
    style: impl FnOnce(Field) -> Field + 'static,
) -> Undecided {
    Undecided::new(move |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
        input.update(cx, |input, cx| input.set_selected_range(caret..caret, cx));
        let field = crate::field(label, &input, FieldKind::Boxed, ControlSize::Regular).accessibility_label(label);
        style(field).into_any_element()
    })
}

pub fn name_taken(value: &'static str) -> Undecided {
    example("Name", value, 0, |field| field.correction("Name taken"))
}

pub fn scrolling_name(at_end: bool) -> Undecided {
    let value = "Production builds and integration tests for Apple silicon";
    example("Name", value, if at_end { value.len() } else { 0 }, |field| field.correction("Name taken"))
}

pub fn explained_field() -> Undecided {
    example("Name", "Design Docs", 0, |field| {
        field
            .correction("Name taken")
            .note(FieldNote::Guidance("Agents read this as “Design_Docs”. Add a word to distinguish it.".into()))
    })
}

pub fn invalid_field() -> Undecided {
    example("Name", "Production builds and integration tests for Berlin", 0, |field| {
        field.note(FieldNote::Error(
            "Another server has the same first 32 characters. Change the start of this name.".into(),
        ))
    })
}

pub fn field_warning() -> Undecided {
    example("URL", "https://m.example?token=demo123456789012", 0, |field| {
        field.note(FieldNote::Warning(
            "Every app on this hub can see this URL. If it contains a key, use Key instead where possible.".into(),
        ))
    })
}
