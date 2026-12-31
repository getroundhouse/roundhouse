use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{ControlSize, Corner, InRegion as _, Lined as _, Region, Shaped as _, Space, Type, Typeset as _};

/// Keep the label, which says the `count`, in view as the prompts scroll. `held` says why nothing is sent from the
/// queue by itself, which needs the whole width.
pub fn queued_prompts(
    count: usize,
    prompts: impl IntoIterator<Item = AnyElement>,
    held: Option<SharedString>,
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
    if let Some(held) = held {
        let reason = label.px(Space::Medium).py(Space::Small).line_under(cx).child(held);
        return queue.child(reason).child(rows.p(Space::XSmall)).into_any_element();
    }
    let heading = label
        .id("queue-count")
        .test_support()
        .px(Space::Medium)
        .pt(Space::Small)
        .pb(Space::XSmall)
        .child(format!("Queued · {count}"));
    queue.child(heading).child(rows.px(Space::XSmall).pb(Space::XSmall)).into_any_element()
}

pub fn queued_prompt_height(window: &Window) -> Pixels {
    ControlSize::Small.height(window) + Space::Small.size()
}

pub fn queued_prompt_row(window: &Window) -> Div {
    h_flex()
        .w_full()
        .h(queued_prompt_height(window))
        .gap(Space::Small)
        .px(Space::Small)
        .py(Space::XSmall)
        .corners(Corner::Control)
}

pub fn queued_edit_buttons(focused: bool) -> (look::Button, look::Button) {
    let size = ControlSize::Small;
    let cancel = look::button("cancel-queued-edit", look::ButtonKind::Quiet, size, "Cancel");
    let mut save = look::button("save-queued-edit", look::ButtonKind::Main, size, "Save");
    if focused {
        save = save.after(look::key(look::KeyKind::Plain, "enter"));
    }
    (cancel, save)
}
