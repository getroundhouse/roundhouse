use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyElement, Div, IntoElement, ParentElement as _, Pixels, SharedString, Styled as _, Window, div, px};
use look::{Button, ButtonKind, ControlSize, Space, Type, Typeset as _};

pub fn project(name: impl Into<SharedString>) -> Button {
    look::button("new-workspace-repo", ButtonKind::Borderless, ControlSize::Regular, name)
        .icon(IconName::Folder)
        .gives_way()
}

pub fn repository(name: impl Into<SharedString>) -> Button {
    let name = name.into();
    let label = format!("Repository · {name}");
    look::button("new-workspace-repository", ButtonKind::Quiet, ControlSize::Regular, name)
        .icon(IconName::BookMarked)
        .tooltip(label.clone())
        .accessibility_label(label)
        .gives_way()
}

pub fn provider(name: impl Into<SharedString>) -> Button {
    look::button("new-workspace-provider", ButtonKind::Quiet, ControlSize::Regular, name)
        .icon(IconName::Laptop)
        .gives_way()
        .tooltip("Where the workspace runs")
}

pub fn create_empty() -> Button {
    look::button("new-workspace-empty", ButtonKind::Quiet, ControlSize::Regular, "Create empty workspace")
}

/// Menus stay on one row when the empty action disappears. A single repository or provider needs no menu.
#[must_use]
pub struct Destination {
    project: AnyElement,
    repository: Option<AnyElement>,
    provider: Option<AnyElement>,
    empty: Option<Button>,
}

impl Destination {
    pub fn new(project: impl IntoElement) -> Self {
        Self { project: project.into_any_element(), repository: None, provider: None, empty: None }
    }

    pub fn repository(mut self, menu: impl IntoElement) -> Self {
        self.repository = Some(menu.into_any_element());
        self
    }

    pub fn provider(mut self, menu: impl IntoElement) -> Self {
        self.provider = Some(menu.into_any_element());
        self
    }

    pub fn empty(mut self, button: Button) -> Self {
        self.empty = Some(button);
        self
    }

    pub(super) fn draw(self, width: Pixels, window: &Window) -> Div {
        let mut title =
            h_flex().w_full().pl(Space::Small).child(div().typeset(Type::PageTitle, window).child("New workspace"));
        let mut choices =
            h_flex().w_full().gap(Space::XSmall).child(self.project).children(self.repository).children(self.provider);
        if let Some(empty) = self.empty {
            let action = h_flex().flex_none().ml_auto().child(empty);
            if width < px(546.0) {
                title = title.child(action);
            } else {
                choices = choices.child(action);
            }
        }
        v_flex().w_full().gap(Space::Small).pb(Space::Large).child(title).child(choices)
    }
}
