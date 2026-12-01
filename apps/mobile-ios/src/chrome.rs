use gpui_kit::assets::IconName;
use gpui_kit::{AnyElement, App, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div};
use look::{ButtonKind, ControlSize};
use protocol::model::Workspace;

use crate::hub_link::LinkState;

/// As tall as iOS asks of anything tapped on a handheld.
pub(crate) const TAPPED: ControlSize = ControlSize::Large;

pub(crate) fn header(
    title: SharedString,
    under: Option<SharedString>,
    back: Option<look::Button>,
    end: Vec<look::Button>,
    window: &Window,
    cx: &App,
) -> look::TopBar {
    let bar = look::top_bar(title).clear(crate::safe_area::insets(window, cx).safe_area.top);
    let bar = under.into_iter().fold(bar, look::TopBar::under);
    let bar = back.into_iter().fold(bar, look::TopBar::start);
    end.into_iter().fold(bar, look::TopBar::end)
}

pub(crate) fn back() -> look::Button {
    icon_button("back", IconName::ChevronLeft, "Back")
}

pub(crate) fn icon_button(id: impl Into<ElementId>, icon: IconName, label: &'static str) -> look::Button {
    look::icon_button(id, ButtonKind::Borderless, TAPPED, icon).accessibility_label(label)
}

pub(crate) fn connection(state: &LinkState) -> SharedString {
    match state {
        LinkState::Connecting => "Connecting…".into(),
        LinkState::Ready => "Connected".into(),
        LinkState::Unreachable(_) => "Can't reach it. Trying again".into(),
        LinkState::HubOlder(_) => "Can't connect. Trying again".into(),
        LinkState::Refused(_) => "Can't connect".into(),
    }
}

pub(crate) fn error(error: SharedString) -> look::Banner {
    look::banner(look::BannerKind::Error).id("error").child(error)
}

pub(crate) fn empty(heading: impl Into<SharedString>, says: impl Into<SharedString>) -> AnyElement {
    div().flex_1().child(look::empty(look::EmptyKind::Missing, heading).says(says)).into_any_element()
}

pub(crate) fn branch_under_name(workspace: &Workspace) -> Option<SharedString> {
    let branch = workspace.branch.to_string();
    (branch != workspace.label()).then(|| branch.into())
}
