//! One wait per interruption, including all its automatic and manual retries.

use std::time::Duration;

use gpui_kit::{Context, Global, Task};

use super::{AppView, ConnectionFailure, HubSource, Linking, Updating};

const REVEAL_AFTER: Duration = Duration::from_secs(1);
const WARN_AFTER: Duration = Duration::from_secs(30);

pub(crate) struct Installed(pub(crate) String);
impl Global for Installed {}

#[derive(Clone, Copy, Default)]
pub enum ConnectionStage {
    #[default]
    Connecting,
    Starting,
    Loading,
}

impl ConnectionStage {
    pub(super) fn heading(self) -> &'static str {
        match self {
            Self::Connecting => "Connecting",
            Self::Starting => "Starting hub",
            Self::Loading => "Loading workspaces",
        }
    }
}

#[derive(Default)]
enum Delay {
    #[default]
    Idle,
    Quiet {
        revealed: bool,
        _timer: Task<()>,
    },
    Elapsed,
}

#[derive(Default)]
pub(super) struct Progress {
    pub(super) installed: Option<String>,
    pub(super) stage: ConnectionStage,
    pub(super) updating: bool,
    pub(super) opened: bool,
    delay: Delay,
}

impl Progress {
    pub(super) fn start(hub: &HubSource, cx: &mut Context<AppView>) -> Self {
        let mut progress = Self::default();
        if cx.has_global::<Installed>() && crate::settings::get(cx).selected_hub.as_ref() == hub.hub_key() {
            progress.installed = Some(cx.remove_global::<Installed>().0);
        }
        progress.change(&Linking::Connecting, cx);
        progress
    }

    pub(super) fn watch_start(hub: &mut HubSource, cx: &mut Context<AppView>) -> Option<Task<()>> {
        if hub.remote.is_some() {
            return None;
        }
        let (changed, starting) = flume::unbounded();
        hub.starting = Some(changed);
        Some(cx.spawn(async move |this, cx| {
            while let Ok(starting) = starting.recv_async().await {
                let changed = this.update(cx, |view, cx| {
                    if matches!(view.link.state(), client_core::link::LinkState::Connecting(_)) {
                        view.progress.stage =
                            if starting { ConnectionStage::Starting } else { ConnectionStage::Connecting };
                    }
                    cx.notify();
                });
                if changed.is_err() {
                    break;
                }
            }
        }))
    }

    pub(super) fn late(&self) -> bool {
        matches!(self.delay, Delay::Elapsed)
    }

    pub(super) fn change(&mut self, linking: &Linking, cx: &mut Context<AppView>) {
        if !matches!(linking, Linking::Connecting | Linking::Failed(ConnectionFailure::Unreachable)) {
            self.opened |= matches!(linking, Linking::Ready);
            self.delay = Delay::Idle;
            self.installed = None;
            self.stage = ConnectionStage::Connecting;
            self.updating = false;
            return;
        }
        if !matches!(self.delay, Delay::Idle) {
            return;
        }
        let reveal = self.opened.then(|| cx.background_executor().timer(REVEAL_AFTER));
        let deadline = cx.background_executor().timer(WARN_AFTER);
        let timer = cx.spawn(async move |this, cx| {
            if let Some(reveal) = reveal {
                reveal.await;
                let _ = this.update(cx, |view, cx| {
                    if let Delay::Quiet { revealed, .. } = &mut view.progress.delay {
                        *revealed = true;
                        cx.notify();
                    }
                });
            }
            deadline.await;
            let _ = this.update(cx, |view, cx| {
                if view.following.is_some() {
                    view.progress.delay = Delay::Elapsed;
                    view.link_changed(cx);
                }
            });
        });
        self.delay = Delay::Quiet { revealed: false, _timer: timer };
    }
}

pub(crate) enum HubSignal {
    Working,
    Warning,
    Error,
    Detail,
}

impl AppView {
    pub(crate) fn switcher_status(&self, cx: &gpui_kit::App) -> Option<(&'static str, HubSignal)> {
        match &self.linking {
            Linking::Connecting if self.preparing_restart() => None,
            Linking::Connecting if self.progress.updating => Some(("Updating", HubSignal::Working)),
            Linking::Connecting if self.progress.opened => Some(("Reconnecting", HubSignal::Working)),
            Linking::Connecting => Some(("Connecting", HubSignal::Working)),
            Linking::Ready if matches!(self.build_line(cx).update, Some(Updating::Hub { updating: true, .. })) => {
                Some(("Updating", HubSignal::Working))
            }
            Linking::Ready if self.workspace_warning(&self.records, cx).is_some() => {
                Some(("Refresh failed", HubSignal::Warning))
            }
            Linking::Ready => None,
            Linking::Stopped(_) => Some(("Stopped", HubSignal::Warning)),
            Linking::Failed(failure) => {
                let signal = match failure {
                    ConnectionFailure::Unreachable => HubSignal::Warning,
                    _ if failure.needs_attention() => HubSignal::Error,
                    _ => HubSignal::Detail,
                };
                Some((failure.switcher_label(), signal))
            }
        }
    }

    /// Brief disconnects should not move the title. The full switcher already has room for progress.
    pub(crate) fn corner_status(&self, cx: &gpui_kit::App) -> Option<(&'static str, HubSignal)> {
        if !self.linking.keeps_page() {
            return None;
        }
        if matches!(self.linking, Linking::Connecting)
            && !self.progress.updating
            && matches!(self.progress.delay, Delay::Quiet { revealed: false, .. })
        {
            return None;
        }
        self.switcher_status(cx)
    }
}

#[cfg(any(test, feature = "testing"))]
impl AppView {
    /// Holds one step for a picture, even when the gallery's hub is already connected.
    pub fn show_connecting_stage(&mut self, stage: ConnectionStage, installed: Option<&str>, cx: &mut Context<Self>) {
        self.following = None;
        self.show_connecting(cx);
        self.progress.stage = stage;
        self.progress.installed = installed.map(str::to_owned);
    }
}
