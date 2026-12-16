use gpui_kit::component::input::InputState;
use gpui_kit::component::{IconName, v_flex};
use gpui_kit::{App, AppContext as _, IntoElement, ParentElement as _, Styled, Window, relative};

use super::super::Undecided;
use super::palette::Surfaces;
use crate::{ControlSize, Field, FieldKind, Space, colors, field};

impl Surfaces {
    /// Fit the selection and caret to the type, even in a taller control.
    pub(super) fn boxed(&self, control: Field, window: &Window, cx: &App) -> impl IntoElement + Styled {
        control
            .drawn(window, cx, self.field_focus, |input| input.size_full().line_height(relative(1.25)))
            .px(Space::Medium)
    }
}

/// Hold the focus edge on the name so it can be judged beside an idle search at each size.
pub fn field_focus() -> Undecided {
    Undecided::new(move |window, cx| {
        let s = Surfaces::from(colors(cx));
        let name = cx.new(|cx| InputState::new(window, cx).default_value("Tidy up the project settings"));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search settings"));
        let name = field("name", &name, FieldKind::Boxed, ControlSize::Large);
        let search = field("search", &search, FieldKind::Boxed, ControlSize::Regular).icon(IconName::Search);
        v_flex()
            .w_full()
            .gap(Space::Medium)
            .child(s.boxed(name, window, cx).border_color(s.field_focus))
            .child(s.boxed(search, window, cx))
            .into_any_element()
    })
}
