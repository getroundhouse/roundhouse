//! Keep a PR's chip and its failed check together. The room beside the count varies with the chat pane's width.
use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, App, AvailableSpace, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, canvas, div, point, px, size,
};
use look::{Hand as _, Space, Type, Typeset as _};

pub(crate) struct FollowChip {
    pub(crate) chip: Box<dyn Fn() -> AnyElement>,
    pub(crate) failure: Option<String>,
}

impl FollowChip {
    fn draw(&self, short: bool, window: &Window, cx: &App) -> AnyElement {
        let chip = (self.chip)();
        let Some(failure) = &self.failure else { return chip };
        let words = if short { "failed".to_owned() } else { failure.clone() };
        h_flex()
            .gap(Space::Small)
            .typeset(Type::Body, window)
            .text_color(look::colors(cx).text_muted)
            .child(chip)
            .child(words)
            .into_any_element()
    }
}

pub(super) fn fitted(
    mut chips: Vec<FollowChip>,
    total: usize,
    toggle: impl Fn(&mut App) + Clone + 'static,
) -> impl IntoElement {
    chips.sort_by_key(|chip| chip.failure.is_none());
    canvas(
        move |bounds, window, cx| {
            let mut shown = fit(&chips, total, toggle, bounds.size.width, window, cx);
            let mut x = bounds.origin.x;
            for (item, extent) in &mut shown {
                let y = bounds.origin.y + (bounds.size.height - extent.height) / 2.0;
                item.prepaint_at(point(x, y), window, cx);
                x += extent.width + Space::Small.size();
            }
            shown
        },
        |_, shown, window, cx| {
            for (mut item, _) in shown {
                item.paint(window, cx);
            }
        },
    )
    .flex_1()
    .min_w_0()
    .h_full()
}

fn fit(
    chips: &[FollowChip],
    total: usize,
    toggle: impl Fn(&mut App) + Clone + 'static,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Vec<(AnyElement, gpui_kit::Size<Pixels>)> {
    let room = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
    let mut shown = Vec::new();
    let mut used = px(0.0);
    for entry in chips {
        let mut chip = entry.draw(false, window, cx);
        let extent = chip.layout_as_root(room, window, cx);
        if used + extent.width > width {
            break;
        }
        used += extent.width + Space::Small.size();
        shown.push((chip, extent));
    }
    // Only reserve room for the hidden count once a whole chip wouldn't fit.
    let mut short = chips.first().filter(|entry| entry.failure.is_some());
    while shown.len() < total {
        if shown.is_empty()
            && let Some(entry) = short.take()
        {
            let mut first = entry.draw(true, window, cx);
            let extent = first.layout_as_root(room, window, cx);
            used = extent.width + Space::Small.size();
            shown.push((first, extent));
        }
        let hidden = total - shown.len();
        let open = toggle.clone();
        let mut more = div()
            .id("more-follows")
            .role(Role::Button)
            .aria_label(format!("Show {hidden} more follows"))
            .hand()
            .on_click(move |_, _, cx| open(cx))
            .typeset(Type::Body, window)
            .text_color(look::colors(cx).text_muted)
            .child(format!("+{hidden}"))
            .test_support()
            .into_any_element();
        let extent = more.layout_as_root(room, window, cx);
        if used + extent.width <= width {
            shown.push((more, extent));
            break;
        }
        let Some((_, last)) = shown.pop() else { break };
        used -= last.width + Space::Small.size();
    }
    shown
}
