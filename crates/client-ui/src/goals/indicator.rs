//! The composer, transcript card and Review shortcut share a goal's title and icon at either size.

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{AnyElement, App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div};
use look::{IconSize, IconSizing as _, Type, Typeset as _};
use protocol::capability::turns::GoalStatus;

use crate::satin::{self, Finish};

#[derive(Clone, Copy)]
pub enum Indicator {
    Draft,
    Starting,
    StartFailed,
    PauseFailed,
    Status(GoalStatus),
}

#[derive(Debug, PartialEq, Eq)]
enum GoalIcon {
    Satin(Finish),
    Checking,
    Paused,
    Failed,
}

impl Indicator {
    pub fn title(self) -> &'static str {
        match self {
            Self::Draft => "Set goal",
            Self::Starting => "Starting goal…",
            Self::StartFailed => "Couldn’t start goal",
            Self::PauseFailed => "Couldn’t pause goal",
            Self::Status(GoalStatus::Active) => "Goal",
            Self::Status(GoalStatus::Paused) => "Goal paused",
            Self::Status(GoalStatus::Blocked) => "Goal blocked",
            Self::Status(GoalStatus::Limited) => "Usage limit reached",
            Self::Status(GoalStatus::OverBudget) => "Goal budget reached",
            Self::Status(GoalStatus::Met) => "Goal met",
            Self::Status(GoalStatus::Proposed | GoalStatus::Unknown) => "Checking goal…",
        }
    }

    fn mark(self) -> GoalIcon {
        match self {
            Self::Draft | Self::Starting | Self::Status(GoalStatus::Active) => GoalIcon::Satin(Finish::Copper),
            Self::Status(GoalStatus::Blocked | GoalStatus::Limited | GoalStatus::OverBudget) => {
                GoalIcon::Satin(Finish::SoftAmber)
            }
            Self::Status(GoalStatus::Met) => GoalIcon::Satin(Finish::Green),
            Self::Status(GoalStatus::Proposed | GoalStatus::Unknown) => GoalIcon::Checking,
            Self::Status(GoalStatus::Paused) => GoalIcon::Paused,
            Self::StartFailed | Self::PauseFailed => GoalIcon::Failed,
        }
    }

    pub fn icon(self, size: IconSize, window: &Window, cx: &App) -> AnyElement {
        let colors = look::colors(cx);
        let plain = |name, ink| Icon::new(name).sized(size, window).text_color(ink).into_any_element();
        match self.mark() {
            GoalIcon::Satin(finish) => satin::icon(IconName::Goal, size, finish, window),
            GoalIcon::Checking => plain(IconName::Goal, colors.text_muted),
            GoalIcon::Paused => plain(IconName::Pause, colors.text_muted),
            GoalIcon::Failed => plain(IconName::TriangleAlert, colors.error),
        }
    }

    pub(super) fn composer_label(self, window: &Window, cx: &App) -> Div {
        let colors = look::colors(cx);
        let label = div().typeset(Type::Detail, window);
        let ink = match self.mark() {
            GoalIcon::Satin(Finish::Copper) if matches!(self, Self::Starting) => colors.text_muted,
            GoalIcon::Satin(finish @ Finish::Copper) => return label.child(satin::label(self.title(), finish, cx)),
            GoalIcon::Satin(Finish::SoftAmber) => colors.text,
            GoalIcon::Satin(Finish::Green) => colors.done,
            GoalIcon::Paused | GoalIcon::Checking => colors.text_muted,
            GoalIcon::Failed => colors.error,
        };
        label.text_color(ink).child(self.title())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_goal_keeps_its_satin_finish_through_startup_and_both_kinds_of_limit() {
        for state in [Indicator::Draft, Indicator::Starting, Indicator::Status(GoalStatus::Active)] {
            assert_eq!(state.mark(), GoalIcon::Satin(Finish::Copper));
        }
        for status in [GoalStatus::Blocked, GoalStatus::Limited, GoalStatus::OverBudget] {
            assert_eq!(Indicator::Status(status).mark(), GoalIcon::Satin(Finish::SoftAmber));
        }
        assert_eq!(Indicator::Status(GoalStatus::Met).mark(), GoalIcon::Satin(Finish::Green));
    }
}
