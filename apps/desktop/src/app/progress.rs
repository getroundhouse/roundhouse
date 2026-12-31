//! One wait per interruption, including all its automatic and manual retries.

use std::time::Duration;

use client_core::link::LinkState;
use client_ui::{HubStart, HubUpdate};
use gpui_kit::{App, Context, Entity, Global, SharedString, Subscription, Task};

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

pub(super) struct Progress {
    pub(super) installed: Option<String>,
    pub(super) stage: ConnectionStage,
    pub(super) updating: bool,
    pub(super) opened: bool,
    delay: Delay,
    hub_start: Entity<HubStart>,
    _hub_start_changed: Subscription,
}

impl Progress {
    pub(super) fn start(hub: &mut HubSource, cx: &mut Context<AppView>) -> Self {
        let (hub_start, hears) = HubStart::heard_by(cx);
        hub.hears_start = Some(hears);
        let mut progress = Self {
            installed: None,
            stage: ConnectionStage::default(),
            updating: false,
            opened: false,
            delay: Delay::default(),
            _hub_start_changed: cx.observe(&hub_start, |view, _, cx| view.hub_start_changed(cx)),
            hub_start,
        };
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
                    if matches!(view.link.state(), LinkState::Connecting(_)) {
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

    /// The hub's update, while the app waits for it.
    pub(super) fn hub_update(&self, cx: &App) -> Option<HubUpdate> {
        self.hub_start.read(cx).update()
    }

    /// Whether the hub has been reached and is still starting, however long that takes.
    pub(super) fn hears_hub_start(&self, cx: &App) -> bool {
        self.hub_start.read(cx).is_going()
    }

    pub(super) fn forget_hub_start(&self, cx: &mut Context<AppView>) {
        self.hub_start.update(cx, HubStart::forget);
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
        self.wait(false, cx);
    }

    fn wait(&mut self, revealed: bool, cx: &mut Context<AppView>) {
        let reveal = (self.opened && !revealed).then(|| cx.background_executor().timer(REVEAL_AFTER));
        let mut deadline = cx.background_executor().timer(WARN_AFTER);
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
            loop {
                deadline.await;
                match this.update(cx, AppView::is_late) {
                    Ok(false) => deadline = cx.background_executor().timer(WARN_AFTER),
                    Ok(true) | Err(_) => return,
                }
            }
        });
        self.delay = Delay::Quiet { revealed, _timer: timer };
    }
}

pub(crate) enum HubSignal {
    Working,
    Warning,
    Error,
    Detail,
}

impl AppView {
    /// A hub that's saying how its start goes isn't out of reach, however long that takes.
    fn is_late(&mut self, cx: &mut Context<Self>) -> bool {
        if self.progress.hears_hub_start(cx) {
            return false;
        }
        if self.following.is_some() {
            self.progress.delay = Delay::Elapsed;
            self.link_changed(cx);
        }
        true
    }

    fn hub_start_changed(&mut self, cx: &mut Context<Self>) {
        // The last steps can arrive after the connection they were heard on has been made or has gone.
        if self.following.is_some() && !matches!(self.link.state(), LinkState::Connecting(_)) {
            return self.progress.forget_hub_start(cx);
        }
        self.progress.updating |= self.progress.hub_update(cx).is_some();
        if self.progress.hears_hub_start(cx) && !matches!(self.linking, Linking::Connecting) {
            if self.progress.late() {
                self.progress.wait(true, cx);
            }
            self.link_changed(cx);
        }
        cx.notify();
    }

    /// The switcher's status, with how far a hub's update has got where there's room to say.
    pub(crate) fn detailed_status(&self, cx: &App) -> Option<(SharedString, HubSignal)> {
        let (status, signal) = self.switcher_status(cx)?;
        Some((self.with_progress(status, cx), signal))
    }

    fn with_progress(&self, status: &'static str, cx: &App) -> SharedString {
        match self.progress.hub_update(cx).and_then(|update| update.percent) {
            Some(percent) if self.reconnecting_after_update() => format!("{status}, {percent}%").into(),
            Some(_) | None => status.into(),
        }
    }

    pub(crate) fn switcher_status(&self, cx: &App) -> Option<(&'static str, HubSignal)> {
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
    pub(crate) fn corner_status(&self, cx: &App) -> Option<(SharedString, HubSignal)> {
        if !self.linking.keeps_page() {
            return None;
        }
        if matches!(self.linking, Linking::Connecting)
            && !self.progress.updating
            && matches!(self.progress.delay, Delay::Quiet { revealed: false, .. })
        {
            return None;
        }
        self.detailed_status(cx)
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

    pub fn hears_hub_start(&self, cx: &App) -> bool {
        self.progress.hears_hub_start(cx)
    }

    /// Holds a hub's update at `percent`, or before it's known at 0, over whatever page is open.
    pub fn show_hub_updated(&mut self, percent: u8, installed: Option<&str>, cx: &mut Context<Self>) {
        self.show_connecting_stage(ConnectionStage::Connecting, installed, cx);
        self.progress.updating = true;
        self.progress.hub_start.update(cx, |start, cx| start.show_update(percent, cx));
    }
}
