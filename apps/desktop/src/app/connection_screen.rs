//! Before a page opens, progress and recovery share the whole window. Once a page is open, a retry stays on it.

use client_core::records::Snapshot;
use client_core::refusals::couldnt_call;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Div, InteractiveElement as _, IntoElement as _, ParentElement as _, Stateful, Styled as _,
    TestSupportExt as _, Window, div,
};
use look::Typeset as _;

use super::view::{failed, without_a_key};
use super::{AppView, ConnectionFailure, Linking, UpdateQuestion, corner, window_buttons};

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
                .child(body)
                .children(self.toast_stack(window, cx))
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

    pub(crate) fn workspace_warning(&self, records: &Snapshot, cx: &gpui_kit::App) -> Option<String> {
        if let Some(error) = records.directory_error() {
            return Some(couldnt_call("refresh workspaces", error));
        }
        let pane = self.pane_to_draw()?;
        let pane = pane.read(cx);
        if !pane.drawn() {
            return None;
        }
        let id = &pane.workspace().id;
        if let Some(error) = records.workspace_detail_error(id) {
            return Some(couldnt_call("refresh this workspace", error));
        }
        records.terminals_error(id).map(|error| couldnt_call("refresh terminals", error))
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
