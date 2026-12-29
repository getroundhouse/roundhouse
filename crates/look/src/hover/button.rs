use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _,
    Window, div,
};

use super::keys::{DismissHint, HINT};
use super::shown::Shown;
use crate::{Button, Input, motion, tooltips};

#[derive(IntoElement)]
struct WithHint {
    id: ElementId,
    button: Button,
    words: SharedString,
}

impl Button {
    /// A destination worth checking before pressing the button. Let the button itself take focus so
    /// Tab stops only once and Escape can hide the hint without leaving the page.
    pub fn with_focus_tooltip(self, id: impl Into<ElementId>, words: impl Into<SharedString>) -> impl IntoElement {
        WithHint { id: id.into(), button: self, words: words.into() }
    }
}

impl RenderOnce for WithHint {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if Input::of(window) == Input::Touch {
            return self.button.into_any_element();
        }
        let shown = window.use_keyed_state(self.id, cx, |_, _| Shown::default());
        let focus = shown.update(cx, |state, cx| {
            state.open_delay = motion::REST;
            state.focus(window, cx)
        });
        let button = self
            .button
            .track_focus(&focus.trigger)
            .on_hover(window.listener_for(&shown, |state, on: &bool, window, cx| state.on_trigger(*on, window, cx)));
        let trigger = div().relative().child(button);
        if shown.read(cx).open {
            trigger
                .key_context(HINT)
                .on_action(window.listener_for(&shown, |state, _: &DismissHint, window, cx| state.dismiss(window, cx)))
                .child(tooltips::shown_above(self.words, window, cx))
                .into_any_element()
        } else {
            trigger.into_any_element()
        }
    }
}
