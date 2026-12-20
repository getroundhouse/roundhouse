use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{
    ControlSize, Corner, IconSize, IconSizing as _, InRegion as _, Lined as _, Region, Shaped as _, Space, Type,
    Typeset as _,
};

/// Keep the label in view as the prompts scroll. A held queue needs the whole width for its explanation.
pub fn queued_prompts(
    prompts: impl IntoIterator<Item = AnyElement>,
    held: bool,
    scroll: &ScrollHandle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let rows = div()
        .id("queue-rows")
        .test_support()
        .max_h(px(super::TRAY_ROWS_MOST_HEIGHT))
        .overflow_y_scroll()
        .track_scroll(scroll)
        .children(prompts);
    let queue = v_flex().region(Region::Queue).w_full();
    let muted = look::colors(cx).text_muted;
    let label = div().flex_none().typeset(Type::Detail, window).text_color(muted);
    if held {
        let reason =
            label.px(Space::Medium).py(Space::Small).line_under(cx).child("Queued, waiting since the agent stopped");
        return queue.child(reason).child(rows.p(Space::XSmall)).into_any_element();
    }
    let icon = Icon::new(IconName::MessageSquare).sized(IconSize::Regular, window).text_color(muted);
    let heading = h_flex()
        .flex_none()
        .gap(Space::Small)
        .pl(Space::Small)
        .h(ControlSize::Small.height(window) + Space::Small.size())
        .child(h_flex().flex_none().w(look::Size::Inline.width(window)).justify_center().child(icon))
        .child(label.child("Queued"));
    queue
        .child(
            h_flex()
                .w_full()
                .items_start()
                .p(Space::XSmall)
                .gap(Space::XSmall)
                .child(heading)
                .child(rows.min_w_0().flex_1()),
        )
        .into_any_element()
}

pub fn queued_prompt_row() -> Div {
    h_flex().w_full().gap(Space::Small).px(Space::Small).py(Space::XSmall).corners(Corner::Control)
}
