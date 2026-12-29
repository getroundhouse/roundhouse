use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Bounds, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, SharedString,
    Styled as _, TestSupportExt as _, Window, deferred, div, px,
};
use look::{Button, Corner, IconSize, IconSizing as _, Shaped as _, Signal, Space, Type, Typeset as _};

use super::{Destination, Flight, Part};

const DRAFT_WIDTH: Pixels = px(728.0);

impl Flight {
    /// The first line of text lands below the workspace bar, tabs and the prompt's own padding.
    pub fn text_top(window: &Window) -> Pixels {
        look::BarSize::Regular.height(window) * 2.0 + crate::chat_column::top(window).size() + Space::Medium.size()
    }

    /// Paint traveling words over the editor only until they reach the prompt. Text that wraps
    /// differently stays inside the chat viewport, so even a long prompt clears the controls.
    pub fn words(
        self,
        text: impl IntoElement,
        from: Bounds<Pixels>,
        to: Bounds<Pixels>,
        same_breaks: bool,
        clipped: bool,
        cx: &App,
    ) -> AnyElement {
        let (at, opacity) = self.place(Part::Words { same_breaks }, from, to, clipped);
        let traveling = at.origin != to.origin;
        let background = if traveling { self.background(false) } else { 1.0 };
        #[expect(clippy::disallowed_methods, reason = "the prompt background fades in behind the moving text")]
        let fill = look::surfaces(cx).prompt.opacity(background);
        let first = div()
            .id("lifting-prompt")
            .test_support()
            .relative()
            .left(at.origin.x - to.origin.x)
            .top(at.origin.y - to.origin.y)
            .opacity(opacity * self.pending())
            .bg(fill)
            .corners(Corner::Card)
            .py(Space::Medium)
            .px(Space::Large)
            .child(text);
        if traveling { deferred(first).into_any_element() } else { first.into_any_element() }
    }
}

/// The editor keeps its place in the element tree. Only the space around it changes.
#[must_use]
pub struct StartPane {
    composer: AnyElement,
    destination: Option<Destination>,
    above: Option<AnyElement>,
    notice: Option<AnyElement>,
    flight: Option<(Flight, Pixels)>,
}

impl StartPane {
    pub fn new(composer: impl IntoElement) -> Self {
        Self { composer: composer.into_any_element(), destination: None, above: None, notice: None, flight: None }
    }

    pub fn destination(mut self, destination: Destination) -> Self {
        self.destination = Some(destination);
        self
    }

    /// The title bar, first prompt and progress occupy the available space above the composer.
    pub fn starting(mut self, flight: Flight, composer_top: Pixels, content: impl IntoElement) -> Self {
        self.flight = Some((flight, composer_top));
        self.above = Some(content.into_any_element());
        self
    }

    pub fn notice(mut self, content: impl IntoElement) -> Self {
        self.notice = Some(content.into_any_element());
        self
    }

    pub fn draw(self, pane_width: Pixels, window: &Window) -> Div {
        let down = self.flight.map_or(0.5, |(f, _)| f.down());
        let wider = self.flight.map_or(0.0, |(f, _)| f.wider());
        let heading = self.flight.map_or(1.0, |(f, _)| f.heading());
        let limit = DRAFT_WIDTH + (crate::chat_column::COMPOSER_WIDTH - DRAFT_WIDTH) * wider;
        let width = (pane_width - Space::Large.size() * 2.0).min(limit);
        let top = div()
            .relative()
            .w_full()
            .min_h_0()
            .flex_1()
            .flex_grow(down)
            .when_some(self.flight, |top, (_, origin)| top.flex_basis((origin - Space::Large.size()).max(px(0.0))))
            .children(self.above.map(|above| div().absolute().size_full().overflow_hidden().child(above)));
        let column = v_flex()
            .flex_none()
            .w_full()
            .max_w(limit + Space::Large.size() * 2.0)
            .p(Space::Large)
            .when(heading > 0.0, |column| {
                column.children(self.destination.map(|destination| {
                    let bar = destination.draw(width, window).opacity(heading);
                    if self.flight.is_some() {
                        div().relative().w_full().h(px(0.0)).child(div().absolute().bottom_0().w_full().child(bar))
                    } else {
                        div().w_full().child(bar)
                    }
                }))
            })
            .children(self.notice.map(|notice| div().pb(Space::Small).child(notice)))
            .child(self.composer);
        v_flex()
            .relative()
            .size_full()
            .items_center()
            .overflow_hidden()
            .child(top)
            .child(column)
            .child(div().flex_1().flex_grow(1.0 - down))
    }
}

pub fn feedback(message: impl Into<SharedString>, action: Button, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    h_flex()
        .w_full()
        .gap(Space::Small)
        .pl(Space::XSmall)
        .child(Icon::new(IconName::CircleAlert).sized(IconSize::Regular, window).text_color(colors.error))
        .child(div().flex_1().min_w_0().typeset(Type::Body, window).child(message.into()))
        .child(action)
}

pub fn progress(message: impl Into<SharedString>, window: &Window, cx: &App) -> Div {
    progress_with(look::chat_mark(Signal::SettingUp, look::Size::Inline, cx), message, window, cx)
}

pub(super) fn progress_with(
    mark: impl IntoElement,
    message: impl Into<SharedString>,
    window: &Window,
    cx: &App,
) -> Div {
    h_flex()
        .gap(Space::Small)
        .text_color(look::colors(cx).text_muted)
        .child(mark)
        .child(div().typeset(Type::Body, window).child(message.into()))
}
