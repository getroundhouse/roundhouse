//! A summary stands on its own. A request adds actions below it and a failure offers a retry beside its heading.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, canvas,
    div, point, size,
};
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Reach, Space, Type, Typeset as _};

pub enum Response {
    Summary,
    Waiting(Div),
    /// A row of regular buttons that stays visible when the card extends below the chat.
    Pinned(Div, Box<dyn FnOnce(CardVisibility)>),
    Retry(AnyElement),
}

#[derive(Clone, Copy)]
pub struct CardVisibility {
    pub card: Bounds<Pixels>,
    pub view: Bounds<Pixels>,
    pub(crate) actions_away: Option<CardLocation>,
}

#[derive(IntoElement)]
pub struct TranscriptCard {
    pub icon: IconName,
    pub title: SharedString,
    pub body: Div,
    pub response: Response,
}

impl TranscriptCard {
    /// The same satin copper mark for requests with their own layout, such as a plan preview.
    pub fn request_icon(name: IconName, window: &Window) -> AnyElement {
        crate::satin::icon_toned(name, IconSize::Large, crate::satin::Finish::Copper, window, |base, lit| {
            base.blend(look::Strength::Strong.of(lit))
        })
    }

    /// The line above the composer that takes the person back to a card that needs an answer.
    pub fn review(
        id: &'static str,
        mark: AnyElement,
        title: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        location: CardLocation,
    ) -> CardReview {
        let button = look::button(id, ButtonKind::Outlined, ControlSize::Regular, "Review").icon(location.arrow());
        CardReview { mark, title: title.into(), detail: detail.into(), button, actions: None }
    }

    pub fn with_mark(
        mark: AnyElement,
        title: impl Into<SharedString>,
        body: Div,
        response: Response,
        end: Option<look::Button>,
        window: &Window,
    ) -> look::Card {
        let title = title.into();
        let label = div()
            .id("card-title")
            .role(Role::Label)
            .aria_label(title.clone())
            .flex_1()
            .min_w_0()
            .typeset(Type::Heading, window)
            .child(title)
            .test_support();
        let heading = h_flex().gap(Space::Small).child(mark).child(label).children(end);
        let card = look::transcript_card();
        match response {
            Response::Summary => card.child(heading).child(body),
            Response::Waiting(actions) => card.child(heading).child(body).rule().child(actions),
            Response::Pinned(actions, report) => pinned(card.child(heading).child(body), actions, report, window),
            Response::Retry(button) => card.child(heading.child(button)).child(body),
        }
    }
}

impl RenderOnce for TranscriptCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mark = match &self.response {
            Response::Summary | Response::Waiting(_) | Response::Pinned(..) => Self::request_icon(self.icon, window),
            Response::Retry(_) => Icon::new(self.icon)
                .sized(IconSize::Large, window)
                .text_color(look::colors(cx).stopped)
                .into_any_element(),
        };
        Self::with_mark(mark, self.title, self.body, self.response, None, window)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardLocation {
    Above,
    Below,
}

// Leave the full height in the list so that pinning the actions never changes the scroll position.
fn footer_height(window: &Window) -> Pixels {
    look::EDGE + Space::Medium.size() + ControlSize::Regular.height(window)
}

fn pinned(card: look::Card, actions: Div, report: Box<dyn FnOnce(CardVisibility)>, window: &Window) -> look::Card {
    let height = footer_height(window);
    let footer = canvas(
        move |bounds, window, cx| {
            let view = window.content_mask().bounds;
            let showing = bounds.intersect(&view);
            let inset = Space::Medium.size();
            let actions_away = if showing.size.height >= height + inset * 2.0 {
                None
            } else if bounds.center().y < view.center().y {
                Some(CardLocation::Above)
            } else {
                Some(CardLocation::Below)
            };
            // The absolute footer fills the space inside the card's border.
            report(CardVisibility { card: bounds.dilate(look::EDGE), view, actions_away });
            if actions_away.is_some() {
                return None;
            }
            let top = showing.bottom() - height - inset;
            let mut row = v_flex()
                .w_full()
                .when(showing.bottom() < bounds.bottom(), |row| row.bg(look::colors(cx).inset))
                .px(Space::Large)
                .pb(inset)
                .gap(Space::Medium)
                .child(look::line())
                .child(actions)
                .into_any_element();
            let available = size(AvailableSpace::Definite(bounds.size.width), AvailableSpace::MaxContent);
            row.prepaint_as_root(point(bounds.left(), top), available, window, cx);
            Some(row)
        },
        |_, row, window, cx| {
            if let Some(mut row) = row {
                row.paint(window, cx);
            }
        },
    );
    card.child(div().flex_none().h(height)).child(footer.absolute().left_0().right_0().top_0().bottom_0())
}

impl CardLocation {
    pub(crate) fn arrow(self) -> IconName {
        match self {
            Self::Above => IconName::ArrowUp,
            Self::Below => IconName::ArrowDown,
        }
    }
}

#[derive(IntoElement)]
#[must_use]
pub struct CardReview {
    pub(super) mark: AnyElement,
    pub(super) title: SharedString,
    detail: SharedString,
    button: look::Button,
    actions: Option<Div>,
}

impl CardReview {
    pub(crate) fn with_actions(
        mark: AnyElement,
        title: &'static str,
        detail: SharedString,
        button: look::Button,
        actions: Div,
    ) -> Self {
        Self { mark, title: title.into(), detail, button, actions: Some(actions) }
    }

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
        let phone = Reach::of(window) == Reach::Handheld;
        let compact = self.actions.is_some();
        let gap = if compact { Space::Small } else { Space::Medium };
        let label = if phone || self.detail.is_empty() {
            self.title.clone()
        } else {
            format!("{}, {}", self.title, self.detail).into()
        };
        let title = div().emphasis().child(self.title);
        let mut summary = h_flex().flex_1().min_w_0().gap(gap).child(self.mark).child(if phone {
            title.min_w_0()
        } else {
            title.flex_none()
        });
        if !phone {
            let text = self.detail.replace(['\n', '\r'], " ");
            summary =
                summary.child(div().flex_1().min_w_0().truncate().text_color(look::colors(cx).text_muted).child(text));
        }
        let summary = summary.id("review-summary").role(Role::Label).aria_label(label).test_support();
        let text = if compact { ControlSize::Regular.text() } else { Type::Body };
        h_flex().w_full().gap(gap).typeset(text, window).child(summary).child(self.button).children(self.actions)
    }
}
