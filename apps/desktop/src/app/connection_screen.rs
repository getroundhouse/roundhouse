//! Before a page opens, progress and recovery share the whole window. Once a page is open, a retry stays on it.

use client_core::records::Snapshot;
use client_core::refusals::couldnt_call;
use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, Context, Div, IntoElement as _, ParentElement as _, SharedString, Stateful, Styled as _, Window, div,
};

use super::view::{couldnt_start, failed, without_a_key};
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
            Linking::Connecting => self.waiting_for_hub(cx),
            Linking::Failed(ConnectionFailure::NoKey(detail)) if self.hub.remote.is_none() => without_a_key(detail, cx),
            Linking::Failed(ConnectionFailure::Local(reason)) => failed(reason, cx),
            Linking::Failed(ConnectionFailure::DidntStart(why)) if self.hub.remote.is_none() => couldnt_start(why, cx),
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

    fn waiting_for_hub(&self, cx: &Context<Self>) -> AnyElement {
        let update = self.progress.hub_update(cx);
        let updated = update.and_then(|update| update.percent);
        let heading = match (update, updated) {
            (_, Some(percent)) => format!("Updating hub · {percent}%").into(),
            (Some(_), None) => "Updating hub".into(),
            (None, None) => SharedString::from(self.progress.stage.heading()),
        };
        client_ui::waiting_for_hub(heading)
            .updated(updated)
            .says(self.progress.installed.as_ref().map(|version| format!("Roundhouse {version} installed")))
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
