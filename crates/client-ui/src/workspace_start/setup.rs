//! Setup shares the status line with workspace creation and the agent's first turn.
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ClickEvent, IntoElement, ParentElement as _, RenderOnce, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use look::{
    Button, ButtonKind, ControlSize, IconSize, IconSizing as _, InRegion as _, Region, Space, Type, Typeset as _,
};

use super::progress;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupState {
    /// The workspace says setup is running, but the hub hasn't identified the attempt yet.
    Identifying,
    Running,
    Skipping,
    Failed,
    Incomplete,
}

impl SetupState {
    pub fn running(self) -> bool {
        matches!(self, Self::Identifying | Self::Running | Self::Skipping)
    }
}

#[derive(IntoElement)]
#[must_use]
pub struct Setup {
    state: SetupState,
    moving: Option<look::MovingMarks>,
    toggle: Button,
    action: Button,
    log: Option<SharedString>,
}

pub fn setup(state: SetupState, log: Option<SharedString>) -> Setup {
    let toggle = if log.is_some() { "Hide log" } else { "View log" };
    let action = if state.running() {
        look::button("skip-setup", ButtonKind::Quiet, ControlSize::Small, "Skip setup")
            .tooltip("Stops the setup script and sends waiting messages. The agent may find things missing.")
            .off(state != SetupState::Running)
    } else {
        look::button("rerun-setup", ButtonKind::Quiet, ControlSize::Small, "Run again")
    };
    Setup {
        state,
        moving: None,
        toggle: look::button("setup-log", ButtonKind::Quiet, ControlSize::Small, toggle),
        action,
        log,
    }
}

impl Setup {
    pub fn moving(mut self, marks: &look::MovingMarks) -> Self {
        self.moving = Some(marks.clone());
        self
    }

    pub fn on_toggle_log(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.toggle = self.toggle.on_click(handler);
        self
    }

    pub fn on_action(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.action = self.action.on_click(handler);
        self
    }
}

impl RenderOnce for Setup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = look::colors(cx);
        let label = match self.state {
            SetupState::Identifying | SetupState::Running => "Running setup…",
            SetupState::Skipping => "Skipping setup…",
            SetupState::Failed => "Setup failed",
            SetupState::Incomplete => "Setup didn’t finish",
        };
        let title = if self.state.running() {
            if let Some(moving) = self.moving {
                let mark = moving.room(look::Moving::Mark(look::Signal::SettingUp, look::Work::NoPr));
                super::pane::progress_with(mark, label, window, cx)
            } else {
                progress(label, window, cx)
            }
        } else {
            h_flex()
                .h(look::RowSize::Small.height(window))
                .gap(Space::Small)
                .child(Icon::new(IconName::TriangleAlert).sized(IconSize::Large, window).text_color(colors.warning))
                .child(div().typeset(Type::Body, window).text_color(colors.text).child(label))
        };
        let line =
            h_flex().gap(Space::Small).flex_wrap().child(title).child(h_flex().child(self.toggle).child(self.action));
        let heading = v_flex().gap(Space::XSmall).child(line).when(!self.state.running() && self.log.is_some(), |d| {
            d.child(
                div()
                    .pl(Space::XLarge)
                    .typeset(Type::Detail, window)
                    .text_color(colors.text_muted)
                    .child("The agent may be missing files or tools."),
            )
        });
        let muted = colors.text_muted;
        let log = self.log.map(|text| {
            div()
                .region(Region::SetupLog)
                .max_h(px(220.0))
                .overflow_y_scroll()
                .when(!text.is_empty(), |log| {
                    // Wait for the first output. Later reads keep the reader's place.
                    let scroll = window.use_keyed_state("setup-log-scroll", cx, |_, _| {
                        let handle = ScrollHandle::new();
                        handle.scroll_to_bottom();
                        handle
                    });
                    log.track_scroll(scroll.read(cx))
                })
                .pl(Space::XLarge)
                .typeset_code(window, cx)
                .text_color(muted)
                .child(if text.is_empty() { "Nothing yet.".into() } else { text })
        });
        v_flex().w_full().gap(Space::Medium).child(heading).children(log)
    }
}
