//! A little light on the copper strokes beside a request's heading.

use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::{IntoElement, ParentElement as _, Styled as _, div};
use look::on_boards::Undecided;
use look::{Space, Type, Typeset as _};

use crate::TranscriptCard;

pub fn request_icons() -> Undecided {
    Undecided::new(|window, _| {
        let heading = |name, title: &'static str| {
            h_flex()
                .gap(Space::Small)
                .child(TranscriptCard::request_icon(name, window))
                .child(div().typeset(Type::Heading, window).child(title))
        };
        look::transcript_card()
            .child(heading(IconName::MessageCircleQuestionMark, "Which repositories?"))
            .child(heading(IconName::NotebookPen, "Fix the Linux image build"))
            .child(heading(IconName::Terminal, "Run the checks?"))
            .into_any_element()
    })
}
