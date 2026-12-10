use client_ui::plan_mode;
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

    fn send_tapped(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.send_once_dictated(cx) {
            self.send(window, cx);
        }
    }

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
        let planning = self.shown.as_ref().is_some_and(|shown| shown.session.mode.plan);
        let (surface, resting) = plan_mode::colors(planning, colors.control_edge, cx);
        let edge = match (dictating, focused) {
            (true, _) => Strength::Strong.of(colors.brand),
            (false, true) => colors.brand,
            (false, false) => resting,
        };
        let (live, fine_line) = self.dictation_in_the_field(window, cx);
        let field = div()
            .id("composer")
            .relative()
            .flex_1()
            .min_w_0()
            .corners(Corner::Control)
            .border(EDGE)
            .border_color(edge)
            .bg(surface)
            .when(focused, |field| field.focus_ring_style(window, cx))
            .when(planning, |field| field.child(plan_mode::texture(Corner::Control, cx)))
            .child(
                // In the body's lines, and with one line as tall as the button beside it, so they line up.
                Textarea::new(&self.composer)
                    .appearance(false)
                    .typeset(Type::Body, window)
                    .min_h(ControlSize::Large.height(window) - EDGE * 2.0)
                    .aria_label("Message"),
            )
            .children(live)
            .child(fine_line)
            .test_support();
        let typed = h_flex().items_end().gap(Space::Small).child(field).children(actions);
        let under = self.dictation_controls(window, cx).or_else(|| {
            let settings = self.settings_row(window, cx);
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

    /// During a turn Stop stays at the end, and Send shows before it only while something's typed, since a phone's
    /// Return only types a new line. Stop never moves, so a second tap on Send can't land on it.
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
