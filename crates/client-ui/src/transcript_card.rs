//! A summary stands on its own. A request adds actions below it and a failure offers a retry beside its heading.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    AnyElement, App, Div, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div,
};
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Reach, Space, Type, Typeset as _};

pub enum Response {
    Summary,
    Waiting(Div),
    Retry(AnyElement),
}

#[derive(IntoElement)]
pub struct TranscriptCard {
    pub icon: IconName,
    pub title: &'static str,
    pub body: Div,
    pub response: Response,
}

impl TranscriptCard {
    /// The same satin copper mark for requests with their own layout, such as a plan preview.
    pub fn request_icon(name: IconName, window: &Window) -> AnyElement {
        crate::satin::icon(name, IconSize::Large, crate::satin::Finish::Copper, window)
    }

    /// The line above the composer that takes the person back to a card that needs an answer.
    pub fn review(
        id: &'static str,
        mark: AnyElement,
        title: &'static str,
        detail: impl Into<SharedString>,
        location: CardLocation,
    ) -> CardReview {
        let icon = match location {
            CardLocation::Above => IconName::ArrowUp,
            CardLocation::Below => IconName::ArrowDown,
        };
        let button = look::button(id, ButtonKind::Outlined, ControlSize::Regular, "Review").icon(icon);
        CardReview { mark, title, detail: detail.into(), button }
    }

    pub(crate) fn with_mark(
        mark: AnyElement,
        title: &'static str,
        body: Div,
        response: Response,
        window: &Window,
    ) -> look::Card {
        let heading = h_flex()
            .gap(Space::Small)
            .child(mark)
            .child(div().flex_1().min_w_0().typeset(Type::Heading, window).child(title));
        let card = look::transcript_card();
        match response {
            Response::Summary => card.child(heading).child(body),
            Response::Waiting(actions) => card.child(heading).child(body).rule().child(actions),
            Response::Retry(button) => card.child(heading.child(button)).child(body),
        }
    }
}

impl RenderOnce for TranscriptCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mark = match &self.response {
            Response::Summary | Response::Waiting(_) => Self::request_icon(self.icon, window),
            Response::Retry(_) => Icon::new(self.icon)
                .sized(IconSize::Large, window)
                .text_color(look::colors(cx).stopped)
                .into_any_element(),
        };
        Self::with_mark(mark, self.title, self.body, self.response, window)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CardLocation {
    Above,
    Below,
}

#[derive(IntoElement)]
#[must_use]
pub struct CardReview {
    mark: AnyElement,
    title: &'static str,
    detail: SharedString,
    button: look::Button,
}

impl CardReview {
    pub fn in_card(self) -> look::Card {
        look::transcript_card().child(self)
    }

    pub fn on_review(mut self, go: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.button = self.button.on_click(move |_, window, cx| go(window, cx));
        self
    }
}

impl RenderOnce for CardReview {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut summary = div().flex_1().min_w_0();
        if Reach::of(window) != Reach::Handheld {
            let text = self.detail.replace(['\n', '\r'], " ");
            summary = summary.truncate().text_color(look::colors(cx).text_muted).child(text);
        }
        h_flex()
            .w_full()
            .gap(Space::Medium)
            .typeset(Type::Body, window)
            .child(self.mark)
            .child(div().emphasis().child(self.title))
            .child(summary)
            .child(self.button)
    }
}
