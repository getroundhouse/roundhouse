//! Feedback that fits in the control where the person can act.

use gpui_kit::component::input::InputState;
use gpui_kit::{AppContext as _, IntoElement as _, ParentElement as _, Styled as _, div};

use super::Undecided;
use crate::{ControlSize, FieldKind, Type, Typeset as _, colors};

pub fn name_taken(value: &'static str) -> Undecided {
    Undecided::new(move |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
        let status = div().flex_none().typeset(Type::Detail, window).text_color(colors(cx).error).child("Name taken");
        crate::field("name", &input, FieldKind::Boxed, ControlSize::Regular).after(status).into_any_element()
    })
}
