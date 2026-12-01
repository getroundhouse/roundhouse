//! The composer under the chat: what's typed, in a field as tall as the arrow beside it, with what the chat runs
//! with and the microphone under it, and the buttons that send it and stop the agent, or while the agent asks
//! something, that in their place, as on the desktop.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::Textarea;
use gpui_kit::component::{ThemeStyled as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Styled as _,
    TestSupportExt as _, Window, div,
};
use look::{ButtonKind, ControlSize, Corner, EDGE, Lined as _, Shaped as _, Space, Strength, Type, Typeset as _};
use transcript::Transcript;

use super::view::{ChatView, Shown};
use crate::chrome::TAPPED;

impl ChatView {
    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Shown { transcript, .. }) = &self.shown else { return };
        let text = self.composer.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        if transcript.update(cx, |transcript, cx| transcript.send_prompt(text.clone(), cx)) {
            self.error = None;
            self.composer.update(cx, |composer, cx| composer.set_value("", window, cx));
            self.keep_typed(true, cx);
            self.sent_from_composer(text, cx);
        }
    }

    /// Sends what's typed, or while it's dictated into, once the last words are in.
    fn send_tapped(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.send_once_dictated(cx) {
            self.send(window, cx);
        }
    }

    /// What's typed and the button that sends it, or while the agent asks something, that in their place, as on the
    /// desktop. The field's edge is copper while it's focused, with the focus ring, as a field's is, and a fainter
    /// copper while it's dictated into, as the canvas draws it.
    pub(super) fn composer_row(&self, bottom: Pixels, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = div().w_full().flex_none().px(Space::Medium).pt(Space::Small).pb(bottom + Space::Small.size());
        if let Some(question) = self.shown.as_ref().and_then(|shown| shown.transcript.read(cx).question().cloned()) {
            let has_steps = self.shown.as_ref().is_some_and(|shown| shown.todos.is_some());
            return row.when(has_steps, |r| r.line_over(cx)).child(question);
        }
        let actions = self.actions(cx);
        let colors = look::colors(cx);
        let dictating = self.is_dictating(cx);
        let focused = !dictating && self.composer.read(cx).focus_handle(cx).contains_focused(window, cx);
        let edge = match (dictating, focused) {
            (true, _) => Strength::Strong.of(colors.brand),
            (false, true) => colors.brand,
            (false, false) => colors.control_edge,
        };
        let (live, fine_line) = self.dictation_in_the_field(cx);
        let field = div()
            .id("composer")
            .relative()
            .flex_1()
            .min_w_0()
            .corners(Corner::Control)
            .border(EDGE)
            .border_color(edge)
            .bg(colors.inset)
            .when(focused, |field| field.focus_ring_style(window, cx))
            .child(
                // In the body's lines, and with one line as tall as the button beside it, so they line up.
                Textarea::new(&self.composer)
                    .appearance(false)
                    .typeset(Type::Body)
                    .min_h(ControlSize::Large.height() - EDGE * 2.)
                    .aria_label("Message"),
            )
            .children(live)
            .child(fine_line)
            .test_support();
        let typed = h_flex().items_end().gap(Space::Small).child(field).children(actions);
        // What the chat runs with goes under what's typed, as on the desktop, with the microphone at its end. While
        // it's dictated into, Cancel and Finish take that row's place.
        let under = self.dictation_controls(cx).or_else(|| {
            let settings = self.settings_row(cx);
            let microphone = self.microphone(cx);
            (!settings.is_empty() || microphone.is_some()).then(|| {
                h_flex()
                    .items_center()
                    .gap(Space::XSmall)
                    .child(h_flex().flex_1().min_w_0().items_center().gap(Space::XSmall).children(settings))
                    .children(microphone)
                    .into_any_element()
            })
        });
        row.line_over(cx).child(v_flex().gap(Space::XSmall).child(typed).children(under))
    }
    /// Send, and while the agent is in a turn, Stop at the end for the whole of it, as on the desktop, with Send before
    /// it only once something's typed, which steers the agent with it, as the desktop's Enter does, since a phone's
    /// Return only types a new line. So Stop doesn't move during a turn: once Send has sent, what's typed takes its
    /// room, and a second tap lands there rather than on Stop, as the owner decided. Once the turn ends, Send takes the
    /// end again.
    fn actions(&self, cx: &mut Context<Self>) -> Vec<look::Button> {
        let working = self.shown.as_ref().is_some_and(|shown| shown.session.status.in_turn());
        let send = || {
            look::icon_button("send", ButtonKind::Main, TAPPED, IconName::ArrowUp)
                .accessibility_label("Send")
                .off(self.shown.is_none())
                .on_click(cx.listener(|chat, _, window, cx| chat.send_tapped(window, cx)))
        };
        if !working {
            return vec![send()];
        }
        let typed = !self.composer.read(cx).value().trim().is_empty() || self.heard_unsent(cx);
        let stop = look::stop_button("stop", TAPPED, cx).on_click(cx.listener(|chat, _, _, cx| chat.stop(cx)));
        if typed { vec![send(), stop] } else { vec![stop] }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(shown) = &self.shown {
            shown.transcript.update(cx, Transcript::cancel);
        }
    }
}
