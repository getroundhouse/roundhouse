use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, BackGesturePhase, Context, ElementId, InteractiveElement, IntoElement, ParentElement as _,
    SharedString, Styled as _, Window, div,
};
use look::{ButtonKind, ControlSize};
use protocol::model::Workspace;

use crate::hub_link::LinkState;

/// As tall as iOS asks of anything tapped on a handheld.
pub(crate) const TAPPED: ControlSize = ControlSize::Large;

pub(crate) fn header(
    title: SharedString,
    under: Option<SharedString>,
    back: Option<&Back>,
    end: Vec<look::Button>,
    window: &Window,
    cx: &App,
) -> look::TopBar {
    let bar = look::top_bar(title).clear(crate::safe_area::insets(window, cx).safe_area.top);
    let bar = under.into_iter().fold(bar, look::TopBar::under);
    let bar = back.map(Back::button).into_iter().fold(bar, look::TopBar::start);
    end.into_iter().fold(bar, look::TopBar::end)
}

/// The way back from a screen, which both the chevron at its bar's start and a swipe in from its leading edge take, as
/// in a phone's own apps.
pub(crate) struct Back {
    id: ElementId,
    label: SharedString,
    go: Go,
}

type Go = Rc<dyn Fn(&mut Window, &mut App)>;

pub(crate) fn back<V: 'static>(cx: &Context<V>, go: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static) -> Back {
    let go = cx.listener(move |view, (): &(), window, cx| go(view, window, cx));
    Back { id: "back".into(), label: "Back".into(), go: Rc::new(move |window, cx| go(&(), window, cx)) }
}

impl Back {
    pub(crate) fn named(self, id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Back { id: id.into(), label: label.into(), ..self }
    }

    fn button(&self) -> look::Button {
        let go = self.go.clone();
        icon_button(self.id.clone(), IconName::ChevronLeft, "Back")
            .accessibility_label(self.label.clone())
            .on_click(move |_, window, cx| go(window, cx))
    }

    /// Goes back once a swipe from `screen`'s leading edge is let go far enough or fast enough, as iOS judges it, and
    /// not as it starts, since every touch along that edge starts one.
    pub(crate) fn by_swiping<E: InteractiveElement>(&self, screen: E) -> E {
        let go = self.go.clone();
        screen.on_back_gesture(move |swipe, window, cx| {
            if swipe.phase == BackGesturePhase::Committed {
                go(window, cx);
            }
        })
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// While the phone tries again by itself it says so, and once only a person can fix it, it doesn't.
    #[spec_link::spec("hubs/connecting.md", "an-app-whose-connection-to-its-hub-goes-connects-again-by-itself")]
    #[test]
    fn the_phone_says_it_is_trying_again_while_it_is() {
        let said = |state| connection(&state).to_string();

        assert_eq!(said(LinkState::Unreachable("timed out".into())), "Can't reach it. Trying again");
        assert_eq!(said(LinkState::HubOlder("Studio needs updating".into())), "Can't connect. Trying again");
        assert_eq!(said(LinkState::Refused("revoked".into())), "Can't connect");
    }
}
