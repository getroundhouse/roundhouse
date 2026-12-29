use client_transcript::{SetupAction, Transcript};
use gpui_kit::{Context, Entity, SharedString};
use protocol::client::workspaces::{WorkspaceRerunSetup, WorkspaceSetupLog, WorkspacesClient};
use protocol::model::{SetupAttempt, SetupStatus, WorkspaceStatus};

use super::{PaneEvent, WorkspacePane};

const SETUP_LOG_REFRESH: std::time::Duration = std::time::Duration::from_secs(1);

impl WorkspacePane {
    pub(super) fn setup_changed(&mut self, before: SetupStatus, cx: &mut Context<Self>) {
        if self.setup_log.is_none() || self.workspace().setup == before {
            return;
        }
        if matches!(self.workspace().setup, SetupStatus::Failed { .. })
            && self.workspace().status == WorkspaceStatus::Ready
        {
            self.read_setup_log(cx);
        } else {
            self.setup_log = None;
            self.setup_log_refresh = None;
        }
    }

    pub fn toggle_setup_log(&mut self, cx: &mut Context<Self>) {
        if self.setup_log.take().is_some() {
            self.setup_log_refresh = None;
        } else {
            self.setup_log = Some(SharedString::default());
            self.read_setup_log(cx);
        }
        cx.notify();
    }

    /// Closing the log or reading its final lines cancels any earlier read.
    fn read_setup_log(&mut self, cx: &mut Context<Self>) {
        let id = self.workspace().id.clone();
        let linked = self.linked.clone();
        self.setup_log_refresh = Some(cx.spawn(async move |this, cx| {
            loop {
                let log = linked.ask(WorkspaceSetupLog { id: id.clone() }).recv().await;
                let text = log.map_or_else(|e| client_core::refusals::couldnt("read the log", &e), |log| log.text);
                let running = this.update(cx, |t, cx| {
                    if t.setup_log.as_deref() != Some(&text) {
                        t.setup_log = Some(text.into());
                        cx.notify();
                    }
                    t.workspace().setup == SetupStatus::Running
                });
                if !matches!(running, Ok(true)) {
                    return;
                }
                cx.background_executor().timer(SETUP_LOG_REFRESH).await;
            }
        }));
    }

    pub fn rerun_setup(&mut self, cx: &mut Context<Self>) {
        let id = self.workspace().id.clone();
        let starting = self.linked.ask(WorkspaceRerunSetup { id });
        cx.spawn(async move |this, cx| {
            if let Err(e) = starting.recv().await {
                let _ =
                    this.update(cx, |_, cx| cx.emit(PaneEvent::Error(client_core::refusals::couldnt("run setup", &e))));
            }
        })
        .detach();
    }

    /// Only the setup shown, so one started since carries on. The hub says when its script has gone.
    fn skip_setup(&mut self, attempt: SetupAttempt, cx: &mut Context<Self>) {
        let id = self.workspace().id.clone();
        let skipping = self.linked.send(|api: WorkspacesClient| api.skip_setup(id, attempt));
        cx.spawn(async move |this, cx| {
            if let Err(why) = client_core::refusals::worded("skip setup", skipping.await) {
                let _ = this.update(cx, |_, cx| cx.emit(PaneEvent::Error(why)));
            }
        })
        .detach();
    }

    pub(super) fn sync_setup(&self, chat: &Entity<Transcript>, cx: &mut Context<Self>) {
        let shown = self.running_setup.current().ok().flatten().and_then(|read| read.value.running);
        let pane = cx.weak_entity();
        Transcript::sync_setup(
            chat,
            self.workspace().setup,
            shown,
            self.setup_log.as_ref(),
            move |action, cx| {
                let _ = pane.update(cx, |pane, cx| match action {
                    SetupAction::ToggleLog => pane.toggle_setup_log(cx),
                    SetupAction::Skip(attempt) => pane.skip_setup(attempt, cx),
                    SetupAction::RunAgain => pane.rerun_setup(cx),
                });
            },
            cx,
        );
    }
}
