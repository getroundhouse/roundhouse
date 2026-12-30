//! The originating window keeps the hub's refusal until the person clears it or the workspace moves on.

use client_core::ClientError;
use client_core::records::Snapshot;
use gpui_kit::base::Popover;
use gpui_kit::{Context, SharedString, Window};
use look::ToastKind;
use protocol::client::chat_lists::WorkspaceRow;
use protocol::model::{WorkspaceId, WorkspaceStatus};

use super::AppView;
use super::toasts::{Notice, Notices};
use crate::warnings::separate_sentence;

#[derive(Default)]
pub(super) struct Failures(Vec<Failure>);

struct Failure {
    id: WorkspaceId,
    name: String,
    reason: SharedString,
}

// A long title can take up most of a toast by itself. The workspace name also identifies it in the sidebar.
fn brief_name(workspace: &WorkspaceRow) -> &str {
    let title = workspace.label();
    if title.chars().count() > 36 { &workspace.name } else { title }
}

impl Failures {
    pub(super) fn follow(&mut self, records: &Snapshot, notices: &mut Notices) {
        self.0.retain(|failed| {
            let listed = records.workspace(&failed.id).is_some_and(crate::sidebar::lists);
            if !listed {
                notices.clear_archive(&failed.id);
            }
            listed
        });
    }

    pub(super) fn clear(&mut self, id: &WorkspaceId, notices: &mut Notices) {
        self.0.retain(|failure| &failure.id != id);
        notices.clear_archive(id);
    }

    fn add(&mut self, workspace: &WorkspaceRow, reason: &str) {
        self.0.retain(|failure| failure.id != workspace.id);
        self.0.push(Failure {
            id: workspace.id.clone(),
            name: brief_name(workspace).to_owned(),
            reason: separate_sentence(reason).into(),
        });
    }

    pub(super) fn toast(&self, id: &WorkspaceId) -> Option<look::Toast> {
        let failure = self.0.iter().find(|failure| &failure.id == id)?;
        let message = format!("Couldn’t archive {}.", failure.name);
        let detail = if failure.reason.contains('\n') || failure.reason.chars().count() > 80 {
            "See the workspace warning for details.".into()
        } else {
            failure.reason.clone()
        };
        Some(look::toast(format!("archive-toast-{id}"), ToastKind::Warning, message).detail(detail))
    }
}

impl AppView {
    pub(super) fn archive_failed(&mut self, id: &WorkspaceId, error: &ClientError, cx: &mut Context<Self>) {
        // A lost reply doesn't tell us whether the move happened. Never offer a retry on that evidence.
        if matches!(error, ClientError::Api(_))
            && !error.is_not_found()
            && let Some(workspace) = self.records.workspace(id).filter(|w| crate::sidebar::lists(w))
        {
            self.archive_failures.add(workspace, &client_core::refusals::reason(error));
            self.notices.push(Notice::Archive(id.clone()));
            cx.notify();
        } else {
            self.show_error(client_core::refusals::couldnt("archive", error), cx);
        }
    }

    pub(crate) fn archive_warning(
        &self,
        workspace: &WorkspaceRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Popover> {
        let failure = self.archive_failures.0.iter().find(|f| f.id == workspace.id)?;
        if workspace.status != WorkspaceStatus::Ready {
            return None;
        }
        let id = workspace.id.clone();
        let reason = failure.reason.clone();
        let trigger =
            client_ui::sidebar::archive_warning(format!("archive-warning-{id}"), workspace.label(), window, cx);
        let details = crate::sidebar::warning_popover(format!("archive-details-{id}"), trigger, window, cx);
        let app = cx.weak_entity();
        let can_retry = self.is_connected() && self.is_free(cx);
        let title = format!("Couldn’t archive {}", brief_name(workspace));
        Some(details.content(move |_, _, cx| {
            let dismiss = cx.weak_entity();
            let retry = dismiss.clone();
            let clear = app.clone();
            let cleared = id.clone();
            client_ui::sidebar::archive_details(title, reason)
                .on_dismiss(move |_, window, cx| {
                    let _ = dismiss.update(cx, |state, cx| state.dismiss(window, cx));
                    let _ = clear.update(cx, |app, cx| {
                        app.archive_failures.clear(&cleared, &mut app.notices);
                        cx.notify();
                    });
                })
                .retry_off(!can_retry)
                .on_retry(move |_, window, cx| {
                    let _ = retry.update(cx, |state, cx| state.dismiss(window, cx));
                    let _ = app.update(cx, |app, cx| app.archive(id.clone(), false, cx));
                })
        }))
    }
}
