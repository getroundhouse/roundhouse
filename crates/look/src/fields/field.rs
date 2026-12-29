use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, Focusable as _, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, RenderOnce, SharedString, Styled, TestSupportExt as _, Window, div,
};

use super::{FieldKind, FieldNote};
use crate::{ControlSize, Corner, EDGE, IconSizing as _, Shaped as _, Space, Strength, Type, Typeset as _, colors};

pub fn field(id: impl Into<ElementId>, input: &Entity<InputState>, kind: FieldKind, size: ControlSize) -> Field {
    Field {
        id: id.into(),
        input: input.clone(),
        kind,
        size,
        icon: None,
        after: None,
        note: None,
        label: None,
        off: false,
        grows: false,
    }
}

#[derive(IntoElement)]
pub struct Field {
    id: ElementId,
    input: Entity<InputState>,
    kind: FieldKind,
    size: ControlSize,
    icon: Option<IconName>,
    after: Option<Trailing>,
    note: Option<FieldNote>,
    label: Option<SharedString>,
    off: bool,
    grows: bool,
}

enum Trailing {
    Element(AnyElement),
    Correction(SharedString),
}

impl Field {
    #[must_use]
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    #[must_use]
    pub fn after(mut self, after: impl IntoElement) -> Self {
        self.after = Some(Trailing::Element(after.into_any_element()));
        self
    }

    /// A short correction that stays in place while the value scrolls.
    #[must_use]
    pub fn correction(mut self, words: impl Into<SharedString>) -> Self {
        self.after = Some(Trailing::Correction(words.into()));
        self
    }

    #[must_use]
    pub fn note(mut self, note: FieldNote) -> Self {
        self.note = Some(note);
        self
    }

    /// Where nothing beside it says what it's for.
    #[must_use]
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    #[must_use]
    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }

    /// Grows into the room left beside it, rather than filling the width it's in.
    #[must_use]
    pub fn grows(mut self) -> Self {
        self.grows = true;
        self
    }
}

impl RenderOnce for Field {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if let Some(label) = &mut self.label {
            if let Some(Trailing::Correction(words)) = &self.after {
                *label = format!("{label}, {words}").into();
            }
            if let Some(note) = &self.note {
                *label = format!("{label}. {}", note.words()).into();
            }
        }
        let Some(note) = self.note.take() else { return self.drawn(window, cx).into_any_element() };
        let group = if self.grows { v_flex().flex_1().min_w_0() } else { v_flex().w_full() };
        self.grows = false;
        group.gap(Space::XSmall).child(self.drawn(window, cx)).child(note).into_any_element()
    }
}

impl Field {
    fn trailing(&mut self, window: &Window, cx: &App) -> Option<AnyElement> {
        match self.after.take()? {
            Trailing::Element(element) => Some(element),
            Trailing::Correction(words) => {
                let status = div().flex_none().typeset(Type::Detail, window).text_color(colors(cx).error);
                Some(status.child(words).into_any_element())
            }
        }
    }

    pub(crate) fn drawn(mut self, window: &Window, cx: &App) -> impl IntoElement + Styled + use<> {
        let colors = colors(cx);
        let soften = self.kind == FieldKind::Boxed && matches!(self.after, Some(Trailing::Correction(_)));
        let after = self.trailing(window, cx);
        let size = self.size;
        let focused = !self.off && self.input.read(cx).focus_handle(cx).contains_focused(window, cx);
        let gap = match size {
            ControlSize::Small => Space::XSmall,
            ControlSize::Regular | ControlSize::Large => Space::Small,
        };
        // The kit reserves space at the end of its input even with custom styles, so the frame wraps it.
        let input = Input::new(&self.input)
            .appearance(false)
            .disabled(self.off)
            .when_some(self.label, Input::aria_label)
            .px_0()
            .py_0()
            .h_full()
            .typeset(size.text(), window)
            // Fit the selection and caret to the type, even in a taller box.
            .when(self.kind == FieldKind::Boxed, |input| input.size_full().line_height(gpui_kit::relative(1.25)));
        let text = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .child(input)
            .when(soften, |text| text.child(super::edges::fade(self.input.clone())));
        let icon = self.icon.map(|icon| Icon::new(icon).sized(size.icon(), window).text_color(colors.text_muted));
        // A press on the icon or what's at the end puts the cursor in it too, as a press on the text does.
        let to_focus = self.input;
        h_flex()
            .id(self.id)
            .test_support()
            .map(|field| if self.grows { field.flex_1().min_w_0() } else { field.w_full() })
            .h(size.height(window))
            .px(match (self.kind, size) {
                (FieldKind::Boxed, ControlSize::Regular | ControlSize::Large) => Space::Medium.size(),
                _ => size.padding(),
            })
            .gap(gap)
            .when(self.kind == FieldKind::Boxed, |field| {
                field
                    .corners(Corner::Control)
                    .border(EDGE)
                    .border_color(if focused { crate::surfaces(cx).field_focus } else { colors.control_edge })
                    .bg(Strength::Strong.of(colors.control_edge))
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                to_focus.update(cx, |input, cx| input.focus(window, cx));
            })
            .children(icon)
            .child(text)
            .children(after)
    }
}
