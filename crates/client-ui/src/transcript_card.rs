//! Requests put the actions below the body. A failure offers a retry beside its heading.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div};
use look::{IconSize, IconSizing as _, Space, Type, Typeset as _};

pub enum Response {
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

    pub(crate) fn with_mark(
        mark: AnyElement,
        title: &'static str,
        body: Div,
        response: Response,
        window: &Window,
    ) -> impl IntoElement {
        let heading = h_flex()
            .gap(Space::Small)
            .child(mark)
            .child(div().flex_1().min_w_0().typeset(Type::Heading, window).child(title));
        let card = look::transcript_card();
        match response {
            Response::Waiting(actions) => card.child(heading).child(body).rule().child(actions),
            Response::Retry(button) => card.child(heading.child(button)).child(body),
        }
    }
}

impl RenderOnce for TranscriptCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mark = match &self.response {
            Response::Waiting(_) => Self::request_icon(self.icon, window),
            Response::Retry(_) => Icon::new(self.icon)
                .sized(IconSize::Large, window)
                .text_color(look::colors(cx).stopped)
                .into_any_element(),
        };
        Self::with_mark(mark, self.title, self.body, self.response, window)
    }
}
