//! The originating window keeps the hub's refusal until the person clears it or the workspace moves on.

use client_core::ClientError;
use client_core::records::Snapshot;
use gpui_kit::base::Popover;
use gpui_kit::{Anchor, Context, ElementId, SharedString, Window};
use look::{Space, ToastKind};
use protocol::model::{Workspace, WorkspaceId, WorkspaceStatus};

use super::AppView;
use super::toasts::Timed;
use crate::warnings::separate_sentence;

#[derive(Default)]
pub(super) struct Failures(Vec<Failure>);

struct Failure {
    id: WorkspaceId,
    name: String,
    reason: SharedString,
    showing: bool,
}

// A long title can take up most of a toast by itself. The workspace name also identifies it in the sidebar.
fn brief_name(workspace: &Workspace) -> &str {
    let title = workspace.label();
    if title.chars().count() > 36 { &workspace.name } else { title }
}

impl Failures {
    pub(super) fn follow(&mut self, records: &Snapshot) {
        self.0.retain(|failed| records.workspace(&failed.id).is_some_and(crate::sidebar::lists));
    }

    pub(super) fn clear(&mut self, id: &WorkspaceId) {
        self.0.retain(|failure| &failure.id != id);
    }

    fn close(&mut self, id: &WorkspaceId) {
        if let Some(failure) = self.0.iter_mut().find(|failure| &failure.id == id) {
            failure.showing = false;
        }
    }

    fn add(&mut self, workspace: &Workspace, reason: &str) {
        self.clear(&workspace.id);
        // A burst can displace an older toast. Its row still has the full explanation.
        for older in self.0.iter_mut().rev().filter(|f| f.showing).skip(1) {
            older.showing = false;
        }
        self.0.push(Failure {
            id: workspace.id.clone(),
            name: brief_name(workspace).to_owned(),
            reason: separate_sentence(reason).into(),
            showing: true,
        });
    }

    pub(super) fn toasts(&self, cx: &Context<AppView>) -> Vec<Timed> {
        self.0
            .iter()
            .rev()
            .filter(|failure| failure.showing)
            .map(|failure| {
                let id = failure.id.clone();
                let app = cx.weak_entity();
                let name = &failure.name;
                let message = format!("Couldn’t archive {name}.");
                let detail = if failure.reason.contains('\n') || failure.reason.chars().count() > 80 {
                    "See the workspace warning for details.".into()
                } else {
                    failure.reason.clone()
                };
                let toast = look::toast(format!("archive-toast-{id}"), ToastKind::Warning, message).detail(detail);
                Timed::new(ElementId::Name(format!("archive-notice-{id}").into()), toast, move |cx| {
                    let _ = app.update(cx, |app, cx| {
                        app.archive_failures.close(&id);
                        cx.notify();
                    });
                })
            })
            .collect()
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
            cx.notify();
        } else {
            self.show_error(client_core::refusals::couldnt("archive", error), cx);
        }
    }

    pub(crate) fn archive_warning(
        &self,
        workspace: &Workspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Popover> {
        let failure = self.archive_failures.0.iter().find(|f| f.id == workspace.id)?;
        if workspace.status != WorkspaceStatus::Ready {
            return None;
        }
        let id = workspace.id.clone();
        let reason = failure.reason.clone();
        let opened = window.use_keyed_state(format!("archive-open-{id}"), cx, |_, _| false);
        let open = *opened.read(cx);
        let toggled = opened.clone();
        let trigger =
            client_ui::sidebar::archive_warning(format!("archive-warning-{id}"), workspace.label(), window, cx)
                .on_click(cx.listener(move |_, _, _, cx| {
                    toggled.update(cx, |state, _| *state = !open);
                    cx.notify();
                }));
        let app = cx.weak_entity();
        let can_retry = self.is_connected() && self.is_free(cx);
        let title = format!("Couldn’t archive {}", brief_name(workspace));
        Some(
            Popover::new(format!("archive-details-{id}"))
                .anchor(Anchor::TopRight)
                .offset(Space::XSmall.size())
                .trigger(trigger)
                .open(open)
                .on_open_change(cx.listener(move |_, showing: &bool, _, cx| {
                    opened.update(cx, |state, _| *state = *showing);
                    cx.notify();
                }))
                .content(move |_, _, cx| {
                    let dismiss = cx.weak_entity();
                    let retry = dismiss.clone();
                    let clear = app.clone();
                    let cleared = id.clone();
                    client_ui::sidebar::archive_details(title, reason)
                        .on_dismiss(move |_, window, cx| {
                            let _ = dismiss.update(cx, |state, cx| state.dismiss(window, cx));
                            let _ = clear.update(cx, |app, cx| {
                                app.archive_failures.clear(&cleared);
                                cx.notify();
                            });
                        })
                        .retry_off(!can_retry)
                        .on_retry(move |_, window, cx| {
                            let _ = retry.update(cx, |state, cx| state.dismiss(window, cx));
                            let _ = app.update(cx, |app, cx| app.archive(id.clone(), false, cx));
                        })
                }),
        )
    }
}
