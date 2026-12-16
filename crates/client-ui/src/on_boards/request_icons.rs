//! A little light on the copper strokes beside a request's heading.

use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{IconSize, Space, Strength, Type, Typeset as _};

use crate::{TranscriptCard, satin};

#[derive(IntoElement)]
pub struct RequestCard(pub TranscriptCard);

impl RequestCard {
    pub fn icon(name: IconName, window: &Window) -> AnyElement {
        satin::icon_toned(name, IconSize::Large, satin::Finish::Copper, window, |base, lit| {
            base.blend(Strength::Strong.of(lit))
        })
    }
}

impl RenderOnce for RequestCard {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let card = self.0;
        let mark = Self::icon(card.icon, window);
        TranscriptCard::with_mark(mark, card.title, card.body, card.response, None, window)
    }
}

pub fn request_icons() -> Undecided {
    Undecided::new(|window, _| {
        let heading = |name, title: &'static str| {
            h_flex()
                .gap(Space::Small)
                .child(RequestCard::icon(name, window))
                .child(div().typeset(Type::Heading, window).child(title))
        };
        look::transcript_card()
            .child(heading(IconName::MessageCircleQuestionMark, "Which repositories?"))
            .child(heading(IconName::NotebookPen, "Fix the Linux image build"))
            .child(heading(IconName::Terminal, "Run the checks?"))
            .into_any_element()
    })
}
