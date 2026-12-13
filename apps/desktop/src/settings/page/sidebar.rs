use gpui_kit::component::input::InputState;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, IconName, v_flex};
use gpui_kit::{
    App, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Styled as _, Window, div,
};
use look::{IconSizing as _, Lined as _, Typeset as _};

use super::{FIND_KEY, Page, PageId, Section};
use crate::app::TOP_STRIP;

pub(super) const SEARCH_SAYS: &str = "Search settings";
/// A heading's inset, which lines its name up with a page's icon.
const ROW_INSET: look::Space = look::Space::Small;

pub(super) fn sidebar(
    search: &Entity<InputState>,
    sections: &[Section],
    shown: Option<&PageId>,
    chosen: &Entity<Option<PageId>>,
    width: Pixels,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let colors = look::colors(cx);
    let headed = sections.iter().map(|section| {
        let heading = div()
            .h(look::RowSize::Small.height(window))
            .px(ROW_INSET)
            .flex()
            .items_center()
            .typeset(look::Type::Detail, window)
            .text_color(colors.text_muted)
            .child(section.heading);
        let rows = section.pages.iter().map(|page| page_row(page, shown == Some(&page.id), chosen, window, cx));
        v_flex().mt(look::Space::Medium).child(heading).child(v_flex().gap(look::Space::XSmall).children(rows))
    });
    // The rows' fills and the search line up on both sides.
    v_flex()
        .flex_none()
        .w(width)
        .h_full()
        .pt(TOP_STRIP.height(window))
        .px(look::Space::Small)
        .bg(colors.sidebar)
        .line_right(cx)
        .child(search_field(search))
        .child(v_flex().id("settings-pages").flex_1().min_h_0().children(headed).overflow_y_scrollbar())
}

fn search_field(search: &Entity<InputState>) -> impl IntoElement {
    look::field("settings-search", search, look::FieldKind::Boxed, look::ControlSize::Regular)
        .icon(IconName::Search)
        .after(look::key(look::KeyKind::Capped, FIND_KEY))
        .accessibility_label(SEARCH_SAYS)
}

fn page_row(
    page: &Page,
    showing: bool,
    chosen: &Entity<Option<PageId>>,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let (id, chosen) = (page.id.clone(), chosen.clone());
    look::list_row(id.row_id(), look::RowSize::Regular)
        .listed(page.name.clone())
        .chosen(showing)
        .on_click(move |_, _, cx| {
            chosen.update(cx, |chosen, cx| {
                *chosen = Some(id.clone());
                cx.notify();
            });
        })
        .child(Icon::new(page.icon).sized(look::IconSize::Large, window))
        .child(div().text_color(look::colors(cx).text).child(page.name.clone()))
}
