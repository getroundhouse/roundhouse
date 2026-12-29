//! A tool request has to make sense when Review takes someone straight to it.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div};
use look::{Space, Type, Typeset as _};

use super::{Response, TranscriptCard};

/// Roundhouse names the action and its target. Only the reason is in the agent's words.
#[derive(IntoElement)]
pub struct Approval {
    pub icon: Lucide,
    pub question: SharedString,
    pub target: Vec<(&'static str, SharedString)>,
    pub reason: Option<(SharedString, SharedString)>,
    pub input: Option<Div>,
    pub effect: Option<SharedString>,
    pub controls: Div,
}

impl RenderOnce for Approval {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = look::colors(cx);
        let mut body = v_flex().gap(Space::Medium);
        if !self.target.is_empty() {
            let fields = self.target.into_iter().map(|(label, value)| {
                v_flex()
                    .flex_1()
                    .child(div().typeset(Type::Detail, window).text_color(colors.text_muted).child(label))
                    .child(div().child(value))
            });
            body = body
                .child(h_flex().flex_wrap().gap_x(Space::XLarge).gap_y(Space::XSmall).children(fields))
                .child(look::line());
        }
        let explanation = |label: SharedString, words: SharedString| {
            v_flex()
                .gap(Space::XSmall)
                .child(div().typeset(Type::Detail, window).emphasis().text_color(colors.text_muted).child(label))
                .child(div().child(words))
        };
        if let Some((who, reason)) = self.reason {
            body = body.child(explanation(who, reason));
        }
        TranscriptCard {
            icon: self.icon,
            title: self.question,
            body: body
                .children(self.input)
                .children(self.effect.map(|words| explanation("If you approve".into(), words))),
            response: Response::Waiting(self.controls),
        }
    }
}
