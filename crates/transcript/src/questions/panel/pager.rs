use gpui_kit::component::{IconName, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div, px,
};
use look::{Hand as _, Typeset as _};
use protocol::capability::asking::QuestionAnswer;

use super::QuestionPanel;
use super::heading::said;

/// It starts where the rows' numbers do.
pub(super) fn more_waiting(more: usize, window: &Window, cx: &mut Context<QuestionPanel>) -> Option<AnyElement> {
    let muted = look::colors(cx).text_muted;
    let waiting = |more| {
        said("question-more-waiting", format!("{more} more waiting"))
            .pl(look::Space::Small)
            .typeset(look::Type::Detail, window)
            .text_color(muted)
    };
    (more > 0).then(|| waiting(more).test_support().into_any_element())
}

pub(super) fn pager(
    panel: &QuestionPanel,
    answered: &[Option<QuestionAnswer>],
    window: &Window,
    cx: &mut Context<QuestionPanel>,
) -> Option<AnyElement> {
    let count = panel.asked.len();
    if count < 2 {
        return None;
    }
    let showing = panel.showing;
    let colors = look::colors(cx);
    let (foreground, muted) = (colors.text, colors.text_muted);
    let dots: Vec<AnyElement> = answered
        .iter()
        .enumerate()
        .map(|(q, answer)| {
            let inner = div()
                .size(px(8.0))
                .rounded_full()
                .map(|d| if answer.is_some() { d.bg(foreground) } else { d.border(look::EDGE).border_color(muted) });
            div()
                .id(ElementId::Name(format!("question-dot-{q}").into()))
                .size(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .hand()
                .when(q == showing, |d| d.border(look::EDGE).border_color(muted))
                .on_click(cx.listener(move |this, _, window, cx| this.show(q, window, cx)))
                .child(inner)
                .test_support()
                .into_any_element()
        })
        .collect();
    let arrow =
        |id: &'static str, icon: IconName, tooltip: &'static str, by: isize, cx: &mut Context<QuestionPanel>| {
            let ends = if by < 0 { showing == 0 } else { showing + 1 == count };
            look::icon_button(id, look::ButtonKind::Quiet, look::ControlSize::Small, icon)
                .tooltip(tooltip)
                .off(ends)
                .on_click(cx.listener(move |this, _, window, cx| this.step(by, window, cx)))
        };
    let back = arrow("question-back", IconName::ChevronLeft, "Previous question", -1, cx);
    let next = arrow("question-next", IconName::ChevronRight, "Next question", 1, cx);
    Some(
        h_flex()
            .items_center()
            // The arrows' squares stand out past the panel's edge inside, so their icons line up with it.
            .ml(-look::ControlSize::Small.inset(window))
            .child(back)
            .child(h_flex().gap(look::Space::XSmall).children(dots))
            .child(next)
            .into_any_element(),
    )
}
