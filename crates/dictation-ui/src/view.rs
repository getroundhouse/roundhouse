//! A host can use these without drawing any microphone, as question answers do.

use std::time::Duration;

use gpui_kit::{
    App, Entity, Focusable as _, InteractiveElement, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div,
};
use look::Typeset as _;

use crate::holding::{SPACE_DICTATES_AFTER, SPACE_TALKS_AFTER};
use crate::recording::Started;
use crate::{CancelDictation, Field, HoldToDictate, keys};

pub const LIVE_LINE: &str = "dictation-live";

impl Field {
    /// Keep other key contexts on their own ancestors, since an element has one context.
    pub fn keys<E: InteractiveElement>(surface: E, field: &Entity<Self>) -> E {
        Self::keys_held(surface, field, SPACE_DICTATES_AFTER)
    }

    /// The same, for a surface where Space types nothing, as conversation mode's bar, so holding it talks sooner.
    pub fn keys_to_talk<E: InteractiveElement>(surface: E, field: &Entity<Self>) -> E {
        Self::keys_held(surface, field, SPACE_TALKS_AFTER)
    }

    fn keys_held<E: InteractiveElement>(surface: E, field: &Entity<Self>, after: Duration) -> E {
        let (hold, cancel, down) = (field.downgrade(), field.downgrade(), field.downgrade());
        surface
            .key_context(keys::CONTEXT)
            .on_action(move |_: &HoldToDictate, window, cx| {
                let handled = hold
                    .update(cx, |field, cx| {
                        if !field.input.focus_handle(cx).is_focused(window)
                            || (!field.is_dictating() && !field.can_dictate(cx))
                        {
                            return false;
                        }
                        keys::held(cx);
                        field.start(Started::Key, window, cx);
                        true
                    })
                    .unwrap_or(false);
                if !handled {
                    cx.propagate();
                }
            })
            .on_action(move |_: &CancelDictation, window, cx| {
                let handled = cancel
                    .update(cx, |field, cx| {
                        if !field.is_dictating() {
                            return false;
                        }
                        field.cancel(window, cx);
                        true
                    })
                    .unwrap_or(false);
                if !handled {
                    cx.propagate();
                }
            })
            .capture_key_down(move |event, window, cx| {
                let _ = down.update(cx, |field, cx| field.key_down(event, after, window, cx));
            })
    }

    /// The host supplies the inset that matches its input size.
    pub fn live_line(&self, window: &Window, cx: &App) -> Option<impl IntoElement + Styled + use<>> {
        let text = self.underway.as_ref()?.dictating.live.as_str();
        if text.is_empty() {
            return None;
        }
        Some(
            div()
                .id(LIVE_LINE)
                .role(Role::Status)
                .aria_label(text.to_string())
                .test_support()
                .typeset(look::Type::Body, window)
                .text_color(look::colors(cx).text_muted)
                .child(text.to_string()),
        )
    }
}
