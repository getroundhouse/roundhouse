use gpui_kit::base::ObservedElement;
use gpui_kit::component::Selectable;
use gpui_kit::component::menu::DropdownMenu;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, Div, Hsla, InteractiveElement, Interactivity, IntoElement, RenderOnce, Stateful,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window,
};

use super::Menu;

pub(crate) enum Trigger {
    /// A phone title opens from its middle and stays pressed until the menu closes.
    Title,
    /// A field only shows the press until its menu appears underneath it.
    Field,
}

impl Trigger {
    pub(crate) fn menu(
        self,
        drawn: ObservedElement<Stateful<Div>>,
        pressed: Hsla,
        build: impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static,
        window: &Window,
    ) -> impl IntoElement {
        let (anchor, stay_pressed) = match self {
            Self::Title => (Anchor::TopCenter, true),
            Self::Field => (Anchor::TopLeft, false),
        };
        Button { drawn, open: false, pressed, stay_pressed }
            .dropdown_menu_with_anchor(anchor, super::menu(build, window))
    }
}

#[derive(IntoElement)]
struct Button {
    drawn: ObservedElement<Stateful<Div>>,
    open: bool,
    stay_pressed: bool,
    pressed: Hsla,
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let pressed = self.pressed;
        self.drawn
            .when(self.open && self.stay_pressed, |button| button.bg(pressed))
            .active(move |button| button.bg(pressed))
    }
}

impl Selectable for Button {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl DropdownMenu for Button {}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        self.drawn.style()
    }
}

impl InteractiveElement for Button {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.drawn.interactivity()
    }
}
