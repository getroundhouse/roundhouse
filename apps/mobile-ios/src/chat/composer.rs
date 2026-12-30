use client_core::chat_waits::StopOffer;
use client_transcript::Transcript;
use client_ui::plan_mode;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Styled as _,
    TestSupportExt as _, Window, div,
};
use look::{ButtonKind, ControlSize, Corner, EDGE, Lined as _, Shaped as _, Space, Strength, Type, Typeset as _};
use protocol::client::chat_controls::ChatStatus;
use protocol::prompt::{Prompt, says_or_carries};

use super::view::{ChatView, Shown};
use crate::chrome::TAPPED;

impl ChatView {
    fn waiting_to_send(&self) -> bool {
        !self.draft_ready()
            || self.shown.as_ref().is_none_or(|shown| {
                self.settings.get(&shown.chat.id).is_some_and(|edits| edits.waiting(&shown.chat.controls))
                    || shown.picking_photos.is_some()
            })
            || self.kept.restoring()
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.waiting_to_send() {
            return;
        }
        let text = self.composer.text(cx);
        if self.submit_goal(&text, window, cx) || !says_or_carries(&text, self.kept.files.len()) {
            return;
        }
        let Some(Shown { transcript, chat, .. }) = &self.shown else { return };
        let text = text.trim().to_string();
        let prompt =
            Prompt::carrying(text.clone(), self.kept.files.take()).with_selection(chat.controls.composer_selection());
        if transcript.update(cx, |transcript, cx| transcript.send_prompt_with(prompt, cx)) {
            self.error = None;
            self.composer.clear(window, cx);
            self.keep_typed(true, cx);
            self.sent_from_composer(text, cx);
            cx.notify();
        }
    }

    fn send_tapped(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.send_once_dictated(cx) {
            self.send(window, cx);
        }
    }

    pub(super) fn composer_row(&self, bottom: Pixels, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.links.drawing(cx);
        let row = div().w_full().flex_none().px(Space::Medium).pt(Space::Small).pb(bottom + Space::Small.size());
        if let Some(question) = self.shown.as_ref().and_then(|shown| shown.transcript.read(cx).question().cloned()) {
            let has_steps = self.shown.as_ref().is_some_and(|shown| shown.todos.is_some());
            return row.when(has_steps, |r| r.line_over(cx)).child(question);
        }
        let colors = look::colors(cx);
        let dictating = self.is_dictating(cx);
        let focused = !dictating && self.composer.input.focus_handle(cx).contains_focused(window, cx);
        let planning = self.shown.as_ref().is_some_and(|shown| shown.chat.controls.agent.mode.plan);
        let (surface, resting) = plan_mode::colors(planning, colors.control_edge, cx);
        let edge = match (dictating, focused) {
            (true, _) => Strength::Strong.of(colors.brand),
            (false, true) => colors.brand,
            (false, false) => resting,
        };
        let corner = Corner::Control;
        let (live, fine_line) = self.dictation_in_the_field(corner, window, cx);
        let files =
            self.kept.files.row("attached", window, cx, Self::remove_attached).map(|row| {
                div().id("composer-attachments").px(Space::Small).pt(Space::Small).child(row).test_support()
            });
        let field = div()
            .id("composer")
            .relative()
            .flex_1()
            .min_w_0()
            .corners(corner)
            .border(EDGE)
            .border_color(edge)
            .bg(surface)
            .when(planning, |field| field.child(plan_mode::texture(corner, cx)))
            .children(files)
            .child(self.message_field(window, cx))
            .children(live)
            .child(fine_line)
            .test_support();
        let typed = h_flex().items_end().gap(Space::Small).child(field).children(self.actions(cx));
        let under = self.dictation_controls(window, cx).or_else(|| {
            let settings = self.settings_row(window, cx);
            let microphone = self.microphone(window, cx);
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

    fn message_field(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let field = self
            .composer
            .textarea(&self.links, window, cx)
            .readonly(!self.draft_ready())
            .on_paste(move |item, _, cx| this.update(cx, |chat, cx| chat.paste(item, cx)).unwrap_or(false))
            .typeset(Type::Body, window)
            .aria_label("Message");
        // Centre a single line beside the button and let the field grow with the message.
        h_flex().items_center().min_h(ControlSize::Large.height(window) - EDGE * 2.0).child(field)
    }

    pub(super) fn can_send(&self, cx: &gpui_kit::App) -> bool {
        says_or_carries(&self.composer.text(cx), self.kept.files.len())
    }

    /// Stop stays at the end so a second tap on Send can't land on it.
    fn actions(&self, cx: &mut Context<Self>) -> Vec<look::Button> {
        let offer = self.shown.as_ref().map_or_default(|shown| StopOffer::of(&shown.chat.controls));
        let send = || {
            look::icon_button("send", ButtonKind::Main, TAPPED, IconName::ArrowUp)
                .accessibility_label("Send")
                .off(self.waiting_to_send())
                .on_click(cx.listener(|chat, _, window, cx| chat.send_tapped(window, cx)))
        };
        if offer == StopOffer::Hidden {
            return vec![send()];
        }
        let ready = !offer.blocks_send() && (self.can_send(cx) || self.heard_unsent(cx));
        let stop = look::stop_button("stop", TAPPED, cx)
            .off(offer == StopOffer::Pending)
            .on_click(cx.listener(|chat, _, _, cx| chat.stop(cx)));
        if ready { vec![send(), stop] } else { vec![stop] }
    }

    pub(super) fn stop_banner(&self) -> Option<look::Banner> {
        let view = &self.shown.as_ref()?.chat.controls;
        let message = client_core::chat_waits::of_stop(view)?;
        if matches!(view.activity.status, ChatStatus::Stopping(true)) {
            return Some(crate::chrome::error(message.into()));
        }
        Some(look::banner(look::BannerKind::Warning).id("stop-offline").child(message))
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(shown) = &self.shown {
            shown.transcript.update(cx, Transcript::stop);
        }
    }
}
