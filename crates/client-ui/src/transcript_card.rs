//! A summary stands on its own. A request adds actions below it and a failure offers a retry beside its heading.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Bounds, Div, Element, ElementId, GlobalElementId, InspectorElementId, InteractiveElement as _,
    IntoElement, LayoutId, ParentElement as _, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window, canvas, div, fill, point, px,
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
            Response::Pinned(actions, report) => pinned(card.child(heading).child(body), actions, report),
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

// Lay out the footer in the card so wrapping the question beside the buttons reserves its full height.
// Only move it during prepaint, so scrolling never changes the height of a transcript row.
fn pinned(card: look::Card, actions: Div, report: Box<dyn FnOnce(CardVisibility)>) -> look::Card {
    let bounds = Rc::new(Cell::default());
    let inside = bounds.clone();
    let measure = canvas(move |area, _, _| inside.set(area), |_, (), _, _| {});
    let row = v_flex().flex_none().gap(Space::Medium).child(look::line()).child(actions);
    card.child(measure.absolute().inset_0()).child(Footer {
        card: bounds,
        report: Some(report),
        row: row.into_any_element(),
    })
}

struct Footer {
    card: Rc<Cell<Bounds<Pixels>>>,
    report: Option<Box<dyn FnOnce(CardVisibility)>>,
    row: AnyElement,
}

impl Element for Footer {
    type PrepaintState = Option<Bounds<Pixels>>;
    type RequestLayoutState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.row.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let card = self.card.get();
        let view = window.content_mask().bounds;
        let showing = card.intersect(&view);
        let inset = Space::Medium.size();
        let height = bounds.size.height + inset;
        let fits = height + inset <= view.size.height;
        let actions_away = if showing.size.height >= height + inset || !fits {
            None
        } else if card.center().y < view.center().y {
            Some(CardLocation::Above)
        } else {
            Some(CardLocation::Below)
        };
        if let Some(report) = self.report.take() {
            report(CardVisibility { card: card.dilate(look::EDGE), view, actions_away });
        }
        if actions_away.is_some() {
            return None;
        }
        // A footer taller than the viewport has to scroll with the rest of the card.
        let offset = if fits { showing.bottom() - card.bottom() } else { px(0.0) };
        window.with_element_offset(point(px(0.0), offset), |window| self.row.prepaint(window, cx));
        let mut surface = card;
        surface.origin.y = bounds.top() + offset;
        surface.size.height = height;
        Some(surface)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        surface: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(surface) = *surface {
            if surface.top() < bounds.top() {
                window.paint_quad(fill(surface, look::colors(cx).inset));
            }
            self.row.paint(window, cx);
        }
    }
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
