//! What a hub that can't be used yet says of its start, and the screen that waits for it.

use std::time::Duration;

use client_core::HearsStart;
use gpui_kit::base::Progress;
use gpui_kit::component::v_flex;
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _,
    Task, Window, div,
};
use look::Typeset as _;
use protocol::client::startup::Startup;

/// A quick update would only flash by.
const SHOW_UPDATE_AFTER: Duration = Duration::from_secs(1);

/// How the start goes of the hub a client is waiting for, as the hub says it on the connection being made.
#[derive(Default)]
pub struct HubStart {
    heard: Option<Startup>,
    update: Update,
}

#[derive(Default)]
enum Update {
    #[default]
    None,
    Quiet {
        _shows: Task<()>,
    },
    Shown,
}

impl HubStart {
    /// Hears what's told to the [`HearsStart`], from any thread.
    pub fn heard_by(cx: &mut App) -> (Entity<Self>, HearsStart) {
        let (steps, heard) = flume::unbounded();
        let start = cx.new(|cx: &mut Context<Self>| {
            cx.spawn(async move |this, cx| {
                while let Ok(step) = heard.recv_async().await {
                    if this.update(cx, |start: &mut Self, cx| start.hears(step, cx)).is_err() {
                        return;
                    }
                }
            })
            .detach();
            Self::default()
        });
        (start, HearsStart::new(move |step| drop(steps.send(step.clone()))))
    }

    fn hears(&mut self, step: Startup, cx: &mut Context<Self>) {
        if matches!((&step, &self.update), (Startup::Ready, Update::Quiet { .. })) {
            self.update = Update::None;
        }
        if matches!(step, Startup::UpdatingDatabase { .. }) && matches!(self.update, Update::None) {
            let shows = cx.background_executor().timer(SHOW_UPDATE_AFTER);
            let shows = cx.spawn(async move |this, cx| {
                shows.await;
                let _ = this.update(cx, |start, cx| {
                    start.update = Update::Shown;
                    cx.notify();
                });
            });
            self.update = Update::Quiet { _shows: shows };
        }
        self.heard = Some(step);
        cx.notify();
    }

    /// Forgets what was heard, once the connection it was heard on has been made or has gone.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        if self.heard.is_some() {
            *self = Self::default();
            cx.notify();
        }
    }

    /// Whether the hub is there and still starting, however long that takes.
    pub fn is_going(&self) -> bool {
        match self.heard {
            Some(Startup::Starting | Startup::UpdatingDatabase { .. } | Startup::Ready | Startup::Unknown) => true,
            Some(Startup::Failed(_)) | None => false,
        }
    }

    /// How far the hub's update has got, as a percentage, once it has taken long enough to say so.
    pub fn updated(&self) -> Option<u8> {
        match (&self.update, &self.heard) {
            (Update::Shown, Some(Startup::UpdatingDatabase { percent })) => Some(*percent),
            (Update::Shown, Some(Startup::Ready)) => Some(100),
            _ => None,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn show_update(&mut self, percent: u8, cx: &mut Context<Self>) {
        *self = Self { heard: Some(Startup::UpdatingDatabase { percent }), update: Update::Shown };
        cx.notify();
    }
}

/// Takes the place of what a hub holds until there's some of it to show.
#[derive(IntoElement)]
pub struct WaitingForHub {
    heading: SharedString,
    updated: Option<u8>,
    says: Option<SharedString>,
}

pub fn waiting_for_hub(heading: impl Into<SharedString>) -> WaitingForHub {
    WaitingForHub { heading: heading.into(), updated: None, says: None }
}

impl WaitingForHub {
    /// How far the hub's update has got, as [`HubStart::updated`] has it.
    #[must_use]
    pub fn updated(self, percent: Option<u8>) -> Self {
        Self { updated: percent, ..self }
    }

    #[must_use]
    pub fn says(self, says: Option<impl Into<SharedString>>) -> Self {
        Self { says: says.map(Into::into), ..self }
    }
}

impl RenderOnce for WaitingForHub {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { heading, updated, says } = self;
        let progress = Progress::new("connection-stage").accessibility_label(heading.clone());
        let progress = match updated {
            Some(percent) => progress.value(f32::from(percent)),
            None => progress.indeterminate(true),
        };
        let status = v_flex()
            .items_center()
            .gap(look::Space::XSmall)
            .child(progress.child(div().typeset(look::Type::Heading, window).child(heading)))
            .children(says.map(|says| div().text_color(look::colors(cx).text_muted).child(says)));
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(look::Space::Large)
            .typeset(look::Type::Body, window)
            .child(look::waiting_mark().reached(updated))
            .child(status)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext as _, Entity, TestAppContext};
    use protocol::client::startup::{Startup, StartupFailure};

    use super::{HubStart, SHOW_UPDATE_AFTER};

    fn updated(start: &Entity<HubStart>, cx: &TestAppContext) -> Option<u8> {
        cx.read_entity(start, |start, _| start.updated())
    }

    #[gpui_kit::test]
    fn an_update_shows_once_it_has_gone_on_for_a_second_whether_or_not_it_gets_further(cx: &mut TestAppContext) {
        let (start, hears) = cx.update(HubStart::heard_by);
        hears.hear(&Startup::UpdatingDatabase { percent: 0 });
        cx.run_until_parked();
        assert_eq!(updated(&start, cx), None);
        assert!(cx.read_entity(&start, |start, _| start.is_going()));

        cx.executor().advance_clock(SHOW_UPDATE_AFTER);
        cx.run_until_parked();
        assert_eq!(updated(&start, cx), Some(0));
        hears.hear(&Startup::UpdatingDatabase { percent: 43 });
        cx.run_until_parked();
        assert_eq!(updated(&start, cx), Some(43));
        hears.hear(&Startup::Ready);
        cx.run_until_parked();
        assert_eq!(updated(&start, cx), Some(100), "it holds until the app opens");
    }

    #[gpui_kit::test]
    fn an_update_over_within_a_second_never_shows_however_long_the_app_then_takes(cx: &mut TestAppContext) {
        let (start, hears) = cx.update(HubStart::heard_by);
        hears.hear(&Startup::UpdatingDatabase { percent: 43 });
        hears.hear(&Startup::Ready);
        cx.run_until_parked();

        cx.executor().advance_clock(SHOW_UPDATE_AFTER);
        cx.run_until_parked();
        assert_eq!(updated(&start, cx), None);
        assert!(cx.read_entity(&start, |start, _| start.is_going()));
    }

    #[gpui_kit::test]
    fn a_connection_that_has_gone_leaves_nothing_to_show_on_the_next(cx: &mut TestAppContext) {
        let (start, hears) = cx.update(HubStart::heard_by);
        hears.hear(&Startup::UpdatingDatabase { percent: 43 });
        cx.run_until_parked();
        start.update(cx, HubStart::forget);
        cx.executor().advance_clock(SHOW_UPDATE_AFTER);
        hears.hear(&Startup::Starting);
        cx.run_until_parked();
        assert_eq!(updated(&start, cx), None);

        hears.hear(&Startup::Failed(StartupFailure::DiskFull));
        cx.run_until_parked();
        assert!(!cx.read_entity(&start, |start, _| start.is_going()));
    }
}
