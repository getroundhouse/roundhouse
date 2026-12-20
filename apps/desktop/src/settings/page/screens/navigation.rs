use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    App, ClickEvent, Div, InteractiveElement as _, ParentElement as _, Pixels, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{IconSize, IconSizing as _, RowSize, Space, Type, Typeset as _};
use protocol::model::ConfiguredProvider;

use super::super::layout;

pub(super) fn ordered(providers: &[ConfiguredProvider]) -> Vec<&ConfiguredProvider> {
    let mut list = providers.iter().collect::<Vec<_>>();
    list.sort_by_cached_key(|p| (!p.name.is_local(), p.label().to_lowercase(), &p.name));
    list
}

pub type Handle<A> = Rc<dyn Fn(A, &mut Window, &mut App)>;

pub(super) fn click<A: Clone + 'static>(
    handle: &Handle<A>,
    action: A,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<A> {
    let handle = handle.clone();
    move |_, window, cx| handle(action.clone(), window, cx)
}

pub(super) fn caption(name: impl Into<String>, note: impl Into<String>, window: &Window, cx: &App) -> Div {
    v_flex().flex_1().min_w_0().gap(Space::XSmall).child(div().emphasis().truncate().child(name.into())).child(
        div().truncate().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(note.into()),
    )
}

pub(super) fn arrow(window: &Window, cx: &App) -> Icon {
    Icon::new(IconName::ChevronRight).sized(IconSize::Regular, window).text_color(look::colors(cx).text_faint)
}

pub(super) fn settings(
    label: &str,
    summary: &str,
    beside: bool,
    chosen: bool,
    open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> look::ListRow {
    if beside {
        return client_ui::collections::preferences(label, summary, window, cx).chosen(chosen).on_click(open);
    }
    let icon = Icon::new(IconName::Settings2).sized(IconSize::Large, window).text_color(look::colors(cx).text_muted);
    let content = h_flex()
        .flex_1()
        .min_w_0()
        .gap(Space::Medium)
        .child(icon)
        .child(caption(label, summary, window, cx))
        .child(arrow(window, cx));
    look::list_row("preferences", RowSize::Large)
        .listed(format!("{label}, {summary}"))
        .wraps()
        .on_click(open)
        .child(content)
}

pub(super) fn split(
    settings: Option<look::ListRow>,
    list: Div,
    detail: Div,
    reveal: Option<usize>,
    (width, top): (Pixels, Pixels),
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let scroll = window
        .use_keyed_state("connection-scroll", cx, |_, _| {
            let scroll = ScrollHandle::new();
            if let Some(index) = reveal {
                scroll.scroll_to_item(index);
            }
            scroll
        })
        .read(cx)
        .clone();
    let max = (window.viewport_size().height - top).max(px(180.0));
    let rows = list.id("connection-list").max_h(max).overflow_y_scroll().track_scroll(&scroll).test_support();
    let scroll = gpui_kit::base::ScrollBounce::new("connection-bounce", &scroll, rows);
    let rail = layout::rail(cx).w(width).gap(Space::Large).children(settings).child(scroll);
    h_flex().items_stretch().gap(Space::XXLarge).child(rail).child(detail.flex_1().min_w_0())
}
