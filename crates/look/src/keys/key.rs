use gpui_kit::component::h_flex;
use gpui_kit::component::kbd::Kbd;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, IntoElement, Keystroke, OperatingSystem, ParentElement as _, Pixels, RenderOnce, SharedString, Styled as _,
    Window, div, px,
};

use super::KeyKind;
use crate::{Corner, EDGE, Input, Reach, Shaped as _, Space, Type, Typeset as _, colors};

/// Read for the system it's drawn on, so `secondary` is Cmd on a Mac and Ctrl elsewhere. It shows only with a pointer,
/// and under touch takes no room.
pub fn key(kind: KeyKind, binding: impl Into<SharedString>) -> Key {
    Key { kind, binding: binding.into() }
}

pub(crate) fn menu_key(action: &dyn gpui_kit::Action, window: &Window) -> Option<impl IntoElement> {
    Kbd::binding_for_action(action, None, window)
        .or_else(|| Kbd::global_binding_for_action(action, window))
        .map(|key| key.p_0().border_0().bg(gpui_kit::transparent_white()))
}

/// A capped key's height, taller on a handheld by as much as its text is, so what it says has the same room.
fn height(window: &Window) -> Pixels {
    match Reach::of(window) {
        Reach::Desk => px(16.0),
        Reach::Handheld => px(19.0),
    }
}

/// In the order the kit writes them on a Mac.
const HELD: [char; 4] = ['⌃', '⌥', '⇧', '⌘'];

#[derive(IntoElement)]
pub struct Key {
    kind: KeyKind,
    binding: SharedString,
}

impl Key {
    /// On a Mac each held key is one part, so it can be smaller than the key pressed, as on its keys. Elsewhere the
    /// parts come as one. A binding that isn't a key has none.
    pub fn parts(binding: &str, os: OperatingSystem) -> Vec<String> {
        let Ok(keystroke) = Keystroke::parse_with_os(binding, os) else { return Vec::new() };
        // Escape in words, as it's written elsewhere, since the Mac's symbol for it, a circle with an arrow, reads as
        // undo.
        let said = Kbd::format(&keystroke).replace('⎋', "Esc");
        if !cfg!(target_os = "macos") {
            return vec![said];
        }
        let pressed = said.trim_start_matches(HELD);
        if pressed.is_empty() {
            // A held key pressed on its own, such as Shift, is the key pressed.
            return vec![said];
        }
        let held = said[..said.len() - pressed.len()].chars().map(String::from);
        held.chain([pressed.to_string()]).collect()
    }
}

impl RenderOnce for Key {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let height = height(window);
        if Input::of(window) == Input::Touch {
            // Out of the layout, so whatever it's beside leaves no gap for it either.
            return div().hidden().into_any_element();
        }
        let parts = Key::parts(&self.binding, cx.platform_info().os);
        match self.kind {
            KeyKind::Plain => parts.concat().into_any_element(),
            KeyKind::Capped => {
                let colors = colors(cx);
                let pressed = parts.len().saturating_sub(1);
                let parts = parts
                    .into_iter()
                    .enumerate()
                    .map(|(ix, part)| div().when(ix < pressed, |held| held.typeset(Type::KeyHeld, window)).child(part));
                h_flex()
                    .flex_none()
                    .h(height)
                    .px(Space::XSmall)
                    .gap(Space::XSmall)
                    .corners(Corner::InlineControl)
                    .border(EDGE)
                    .border_color(colors.control_edge)
                    .bg(colors.raised)
                    .typeset(Type::Key, window)
                    .text_color(colors.text_muted)
                    .children(parts)
                    .into_any_element()
            }
        }
    }
}

#[cfg(any(test, feature = "testing"))]
pub(crate) fn kit_key(binding: &'static str) -> Option<Kbd> {
    Keystroke::parse(binding).ok().map(Kbd::new)
}
