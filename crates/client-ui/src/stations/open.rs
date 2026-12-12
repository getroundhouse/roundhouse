use std::time::Instant;

use gpui_kit::base::motion::transition;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, IntoElement as _, ParentElement as _, Styled as _,
    WeakFocusHandle, Window, div,
};
use look::motion;

use super::{Journey, Station, back, station_card, train};
use crate::WorkspaceDetails;

/// Lives for one opening of the workspace card. Train and Back share a focus stop.
struct Open {
    focus: FocusHandle,
    previous: Option<WeakFocusHandle>,
    hovered: bool,
    station_opened: Option<Instant>,
}

impl WorkspaceDetails {
    pub fn popover(
        &self,
        warnings: impl IntoIterator<Item = AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        // The title is a single line. The card's warnings and station story can wrap.
        let card = div().whitespace_normal();
        let Some(station) = Station::for_workspace(&self.name) else {
            return card.child(self.card(warnings, None, window, cx)).into_any_element();
        };
        let key = (ElementId::from("workspace-station"), self.name.clone());
        let state = window.use_keyed_state(key, cx, |_, cx| Open {
            focus: cx.focus_handle().tab_stop(true),
            previous: None,
            hovered: false,
            station_opened: None,
        });
        let open = state.read(cx);
        let focus = open.focus.clone();
        let content = if let Some(start) = open.station_opened {
            let back = back().track_focus(&focus).on_click(window.listener_for(
                &state,
                |open, event: &ClickEvent, window, cx| {
                    open.station_opened = None;
                    // A pointer visit ends back on a hover card, which should close when the pointer leaves.
                    if !event.is_keyboard() {
                        if let Some(previous) = open.previous.take().and_then(|previous| previous.upgrade()) {
                            window.focus(&previous, cx);
                        } else {
                            window.blur(cx);
                        }
                    }
                    cx.notify();
                },
            ));
            let elapsed = if cx.reduce_motion() {
                Journey::arrival()
            } else {
                window.request_animation_frame();
                cx.background_executor().now().saturating_duration_since(start)
            };
            station_card(station, Journey::at(elapsed), back, window, cx)
        } else {
            let reveal = open.hovered || (focus.is_focused(window) && window.last_input_was_keyboard());
            let alpha = transition("reveal-station", f32::from(reveal), motion::fade(), window, cx);
            let train = train(station, alpha, window)
                .track_focus(&focus)
                .on_hover(window.listener_for(&state, |open, over: &bool, _, cx| {
                    open.hovered = *over;
                    cx.notify();
                }))
                .on_click(window.listener_for(&state, |open, _: &ClickEvent, window, cx| {
                    open.previous =
                        window.focused(cx).filter(|focus| *focus != open.focus).map(|focus| focus.downgrade());
                    open.focus.focus(window, cx);
                    open.station_opened = Some(cx.background_executor().now());
                    open.hovered = false;
                    cx.notify();
                }));
            self.card(warnings, Some(train), window, cx)
        };
        card.child(content).into_any_element()
    }
}
