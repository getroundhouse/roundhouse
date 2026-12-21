use std::rc::Rc;

use gpui_kit::component::input::{Escape, InputState};
use gpui_kit::component::{IconName, h_flex};
use gpui_kit::{
    App, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce, Styled as _,
    TestSupportExt as _, Window, div, px,
};

use super::Found;
use crate::colors::colors;
use crate::control_sizes::ControlSize;
use crate::controls::{ButtonKind, icon_button};
use crate::fields::{FieldKind, field};
use crate::over::over;
use crate::region::{InRegion as _, Region};
use crate::space::Space;
use crate::typography::{Type, Typeset as _};

/// Wide enough for a few words and "999 of 1,000": a card's regular width, as what opens over the rest is.
const WIDTH: Pixels = px(380.0);
const TOP: Space = Space::Medium;
const HEIGHT: Pixels = px(36.0);

/// Which way a step goes from the match shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindStep {
    Previous,
    Next,
}

type Handler<E> = Rc<dyn Fn(&E, &mut Window, &mut App)>;

/// A bar over the top right of what it finds in, with what's looked for in `field`, which its host makes and keeps,
/// and what's `found` once something has been looked for.
pub fn find_bar(field: &Entity<InputState>, found: Option<Found>) -> FindBar {
    FindBar { field: field.clone(), found, can_refresh: false, clear_right: px(0.0), on_step: None, on_close: None }
}

#[derive(IntoElement)]
#[must_use]
pub struct FindBar {
    field: Entity<InputState>,
    found: Option<Found>,
    can_refresh: bool,
    clear_right: Pixels,
    on_step: Option<Handler<FindStep>>,
    on_close: Option<Handler<()>>,
}

impl FindBar {
    /// How far down what it's over it reaches, so a host can keep what it shows below it.
    pub fn bottom() -> Pixels {
        TOP.size() + HEIGHT
    }

    /// Clear of what's along the right edge of what it's over, such as a chat's outline.
    pub fn clear_right(mut self, clear: Pixels) -> Self {
        self.clear_right = clear;
        self
    }

    /// A step can find new matches even when the previous count was zero.
    pub fn can_refresh(mut self, yes: bool) -> Self {
        self.can_refresh = yes;
        self
    }

    /// What the buttons for the match before and after do. Enter in the field is the host's, since the field is.
    pub fn on_step(mut self, step: impl Fn(&FindStep, &mut Window, &mut App) + 'static) -> Self {
        self.on_step = Some(Rc::new(step));
        self
    }

    /// What closing it does, with its button or with Escape.
    pub fn on_close(mut self, close: impl Fn(&(), &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(close));
        self
    }
}

impl RenderOnce for FindBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let none = self.found.is_none_or(|found| found.total == 0 && !self.can_refresh);
        let says = self.found.map_or_default(|found| found.said());
        let step = |id: &'static str, icon: IconName, what: &'static str, toward: FindStep| {
            let on_step = self.on_step.clone();
            icon_button(id, ButtonKind::Borderless, ControlSize::Small, icon).off(none).tooltip(what).on_click(
                move |_, window, cx| {
                    if let Some(on_step) = &on_step {
                        on_step(&toward, window, cx);
                    }
                },
            )
        };
        let up = step("find-previous", IconName::ChevronUp, "Previous match", FindStep::Previous);
        let down = step("find-next", IconName::ChevronDown, "Next match", FindStep::Next);
        let (closes, escapes) = (self.on_close.clone(), self.on_close);
        let close = icon_button("find-close", ButtonKind::Borderless, ControlSize::Small, IconName::Close)
            .tooltip("Close")
            .on_click(move |_, window, cx| {
                if let Some(close) = &closes {
                    close(&(), window, cx);
                }
            });
        let bar = h_flex()
            .w(WIDTH)
            .h(HEIGHT)
            .pl(Space::Small)
            .pr(Space::XSmall)
            .gap(Space::XSmall)
            .child(field("find-field", &self.field, FieldKind::Bare, ControlSize::Small).icon(IconName::Search).grows())
            .child(
                div()
                    .id("find-says")
                    .flex_none()
                    .typeset(Type::Detail, window)
                    .text_color(colors(cx).text_muted)
                    .child(says)
                    .test_support(),
            )
            .child(up)
            .child(down)
            .child(close);
        let surface = over(cx)
            .region(Region::FindBar)
            .on_action(move |_: &Escape, window, cx| {
                if let Some(close) = &escapes {
                    close(&(), window, cx);
                }
            })
            .child(bar);
        // A press on it goes to the bar, not what's under it, but the wheel still scrolls what's under it.
        div().absolute().top(TOP).right(self.clear_right).block_mouse_except_scroll().child(surface)
    }
}
