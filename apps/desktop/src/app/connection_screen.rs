//! Before a page opens, progress and recovery share the whole window. Once a page is open, a retry stays on it.

use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Div, InteractiveElement as _, IntoElement as _, ParentElement as _, Stateful, Styled as _,
    TestSupportExt as _, Window, div,
};
use look::Typeset as _;

use super::view::{error_bar, failed, without_a_key};
use super::{AppView, ConnectionFailure, Linking, UpdateQuestion, corner, window_buttons};
use crate::sides::{self, AtTheTop, Side};
use crate::workspace_pane::Showing;

impl AppView {
    pub(super) fn connection_screen(&self, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if self.settings_open()
            || self.home_drawn()
            || self.pane_to_draw().is_some()
            || (self.archived.is_some() && self.linking.keeps_page())
        {
            return None;
        }
        let page = match self.linking() {
            Linking::Connecting => self.waiting_for_hub(window, cx),
            Linking::Failed(ConnectionFailure::NoKey(detail)) if self.hub.remote.is_none() => without_a_key(detail, cx),
            Linking::Failed(ConnectionFailure::Local(reason)) => failed(reason, cx),
            Linking::Failed(ConnectionFailure::Unreachable) if self.hub.remote.is_none() => {
                look::empty(look::EmptyKind::Failed, "Can’t reach the hub")
                    .says("Roundhouse will keep trying.")
                    .answer(super::view::try_again(cx))
                    .into_any_element()
            }
            Linking::Failed(failure) => self.remote_failed(failure, cx),
            Linking::Stopped(stopped) => self.stopped(*stopped, cx),
            Linking::Ready => return None,
        };
        let page = match &self.update_question {
            Some(question @ UpdateQuestion::Restart { .. }) => restart_question(question, cx),
            Some(UpdateQuestion::Finish(_)) | None => page,
        };
        let picker = crate::sidebar::standalone(self, window, cx);
        let body = div().relative().flex_1().min_h_0().child(page).child(picker);
        Some(
            self.root(v_flex(), window, cx)
                .when_some(self.error.clone(), |root, error| {
                    root.child(error_bar(error, AtTheTop::AcrossWindow, window, cx))
                })
                .child(body)
                .children(corner::menus(self, window, cx))
                .children(window_buttons::of_windows(window, cx)),
        )
    }

    fn waiting_for_hub(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let stage = self.progress.stage.heading();
        let status = v_flex()
            .items_center()
            .gap(look::Space::XSmall)
            .child(
                gpui_kit::base::Progress::new("connection-stage")
                    .indeterminate(true)
                    .accessibility_label(stage)
                    .child(div().typeset(look::Type::Heading, window).child(stage)),
            )
            .when_some(self.progress.installed.as_ref(), |column, version| {
                column.child(
                    div()
                        .id("installed-version")
                        .text_color(look::colors(cx).text_muted)
                        .child(format!("Roundhouse {version} installed"))
                        .test_support(),
                )
            });
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(look::Space::Large)
            .child(look::WaitingMark)
            .child(status)
            .into_any_element()
    }

    pub(super) fn reconnect_strip(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let name = self.hub.remote.as_ref().map_or("the hub", |hub| hub.hub_name.as_str());
        let strip = match self.linking() {
            Linking::Failed(ConnectionFailure::Unreachable) => {
                let again = look::button(
                    "retry-connection",
                    look::ButtonKind::Borderless,
                    look::ControlSize::Small,
                    "Try again",
                )
                .on_click(cx.listener(|t, _, _, cx| t.try_again(cx)));
                look::banner(look::BannerKind::Warning)
                    .child(format!("Can’t reach {name}. Retrying automatically."))
                    .answer(again)
            }
            Linking::Connecting if Side::Left.shown(cx).is_none() && !self.settings_open() => {
                let update = if self.reconnecting_after_update() { " after the update" } else { "" };
                let chat = !self.home_drawn()
                    && self.archived.is_none()
                    && self.pane_to_draw().is_some_and(|pane| pane.read(cx).showing() == Showing::Chat);
                let typing = if chat { " You can keep typing." } else { "" };
                look::banner(look::BannerKind::Note).child(format!("Reconnecting to {name}{update}.{typing}"))
            }
            Linking::Ready | Linking::Connecting | Linking::Failed(_) | Linking::Stopped(_) => return None,
        };
        let strip = strip.id("reconnect-strip");
        let strip = if self.error.is_none() || self.settings_open() {
            let at = if self.settings_open() { AtTheTop::AcrossWindow } else { AtTheTop::AboveTheHeader };
            let clear = sides::clearance(at, window, cx);
            strip.clear(clear.start, clear.end)
        } else {
            strip
        };
        Some(strip.into_any_element())
    }
}

fn restart_question(question: &UpdateQuestion, cx: &mut Context<AppView>) -> AnyElement {
    let stay = look::button("update-not-now", look::ButtonKind::Outlined, look::ControlSize::Large, "Keep working")
        .on_click(cx.listener(|t, _, _, cx| t.dismiss_update_question(cx)));
    let go = look::button("update-go-ahead", look::ButtonKind::Main, look::ControlSize::Large, "Restart")
        .on_click(cx.listener(|t, _, _, cx| t.restart_to_update_anyway(cx)));
    look::empty(look::EmptyKind::Failed, question.title())
        .says(question.detail())
        .answer(stay)
        .answer(go)
        .into_any_element()
}
