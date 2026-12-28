use gpui_kit::{
    AnyElement, App, Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
    div, px,
};
use look::{InRegion as _, Lined as _, Region, Typeset as _};
use protocol::client::workspaces::{RunningSetup, WorkspaceRerunSetup, WorkspaceSetupLog, WorkspacesClient};
use protocol::model::SetupStatus;

use super::{PaneEvent, WorkspacePane};

const SETUP_LOG_REFRESH: std::time::Duration = std::time::Duration::from_secs(1);

pub(super) fn setup_log_view(text: String, window: &Window, cx: &App) -> impl IntoElement {
    let colors = look::colors(cx);
    div()
        .region(Region::SetupLog)
        .flex_none()
        .w_full()
        .max_h(px(220.0))
        .overflow_y_scroll()
        .px(look::Space::Medium)
        .py(look::Space::Small)
        .line_over(cx)
        .typeset_code(window, cx)
        .text_color(colors.text_muted)
        .child(SharedString::from(if text.is_empty() { "Nothing yet.".to_string() } else { text }))
}

impl WorkspacePane {
    /// It stays current until setup finishes.
    pub fn toggle_setup_log(&mut self, cx: &mut Context<Self>) {
        if self.setup_log.take().is_some() {
            self.setup_log_refresh = None;
            cx.notify();
            return;
        }
        self.setup_log = Some(String::new());
        self.load_setup_log(cx);
        self.setup_log_refresh = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SETUP_LOG_REFRESH).await;
                let running = this.update(cx, |t, cx| {
                    let running = t.workspace().setup == SetupStatus::Running;
                    if running {
                        t.load_setup_log(cx);
                    }
                    running
                });
                if !matches!(running, Ok(true)) {
                    return;
                }
            }
        }));
        cx.notify();
    }

    pub(super) fn load_setup_log(&mut self, cx: &mut Context<Self>) {
        let reading = self.linked.ask(WorkspaceSetupLog { id: self.workspace().id.clone() });
        cx.spawn(async move |this, cx| {
            let log = reading.recv().await.map(|log| log.text);
            let _ = this.update(cx, |t, cx| {
                if t.setup_log.is_some() {
                    t.setup_log = Some(log.unwrap_or_else(|e| client_core::refusals::couldnt("read the log", &e)));
                    cx.notify();
                }
            });
        })
        .detach();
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
    fn skip_setup(&mut self, shown: RunningSetup, cx: &mut Context<Self>) {
        let id = self.workspace().id.clone();
        let skipping = self.linked.send(|api: WorkspacesClient| api.skip_setup(id, shown.attempt));
        cx.spawn(async move |this, cx| {
            if let Err(why) = client_core::refusals::worded("skip setup", skipping.await) {
                let _ = this.update(cx, |_, cx| cx.emit(PaneEvent::Error(why)));
            }
        })
        .detach();
    }

    /// When it's running, or if it failed.
    pub(super) fn setup_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.running_setup.current().ok().flatten().and_then(|read| read.value.running);
        let (message, running) = match self.workspace().setup {
            SetupStatus::Running if shown.is_some_and(|setup| setup.skipping) => {
                ("Skipping setup. Messages waiting for it go once its script has stopped.", true)
            }
            SetupStatus::Running => {
                ("Setting up this workspace. Messages you send now wait until it's ready or you skip setup.", true)
            }
            SetupStatus::Failed { code: Some(_) } => ("Setup failed, so the agent may find things missing.", false),
            SetupStatus::Failed { code: None } => ("Setup didn't finish, so the agent may find things missing.", false),
            _ => return None,
        };
        let log_label = if self.setup_log.is_some() { "Hide log" } else { "View log" };
        let kind = if running { look::BannerKind::Note } else { look::BannerKind::Warning };
        let last = if running {
            let shown = shown.filter(|setup| !setup.skipping);
            look::button("skip-setup", look::ButtonKind::Borderless, look::ControlSize::Small, "Skip setup")
                .tooltip("Stops the setup script and sends waiting messages. The agent may find things missing.")
                .off(shown.is_none())
                .on_click(cx.listener(move |t, _, _, cx| {
                    if let Some(setup) = shown {
                        t.skip_setup(setup, cx);
                    }
                }))
        } else {
            look::button("rerun-setup", look::ButtonKind::Borderless, look::ControlSize::Small, "Run again")
                .on_click(cx.listener(|t, _, _, cx| t.rerun_setup(cx)))
        };
        Some(
            look::banner(kind)
                .child(message)
                .answer(
                    look::button("setup-log", look::ButtonKind::Borderless, look::ControlSize::Small, log_label)
                        .on_click(cx.listener(|t, _, _, cx| t.toggle_setup_log(cx))),
                )
                .answer(last)
                .into_any_element(),
        )
    }
}
