use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::InputState;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, IconName, v_flex};
use gpui_kit::{
    AnyElement, App, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, SharedString,
    Styled as _, Window, div, px,
};
use look::{IconSizing as _, Lined as _, Typeset as _};

use super::{FIND_KEY, Page, PageId, Section};
use crate::app::TOP_STRIP;

pub(super) const SECONDARY_WIDTH: Pixels = px(220.0);

pub(super) const SEARCH_SAYS: &str = "Search settings";
/// A heading's inset, which lines its name up with a page's icon.
const ROW_INSET: look::Space = look::Space::Small;

pub(super) struct Scope {
    pub width: Pixels,
    pub switcher: Option<AnyElement>,
    pub name: String,
}

fn app(id: &PageId) -> bool {
    matches!(id, PageId::General | PageId::Voice | PageId::Notifications | PageId::Permissions)
}

fn project(id: &PageId) -> Option<&protocol::model::ProjectId> {
    match id {
        PageId::ProjectGeneral(id) | PageId::Repositories(id) | PageId::Machines(id) | PageId::ToolServers(id) => {
            Some(id)
        }
        _ => None,
    }
}

fn app_entry(
    first: &Page,
    shown: Option<&PageId>,
    chosen: &Entity<Option<PageId>>,
    window: &Window,
    cx: &App,
) -> look::ListRow {
    let colors = look::colors(cx);
    row(
        &first.id,
        "settings-app".into(),
        Lucide::AppWindow,
        "App settings".into(),
        shown.is_some_and(app),
        chosen,
        window,
    )
    .child(div().typeset(look::Type::Detail, window).text_color(colors.text_muted).child("This device"))
    .child(Icon::new(Lucide::ChevronRight).sized(look::IconSize::Regular, window))
}

pub(super) fn sidebar(
    search: &Entity<InputState>,
    sections: &[Section],
    shown: Option<&PageId>,
    chosen: &Entity<Option<PageId>>,
    scope: Scope,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let colors = look::colors(cx);
    let headed = sections.iter().map(|section| {
        let rows = v_flex().gap(look::Space::XSmall).mt(look::Space::Medium);
        if let Some(first) = section.pages.first().filter(|p| app(&p.id)) {
            return rows.child(app_entry(first, shown, chosen, window, cx));
        }
        let heading = div()
            .h(look::RowSize::Small.height(window))
            .px(ROW_INSET)
            .flex()
            .items_center()
            .justify_between()
            .typeset(look::Type::Detail, window)
            .text_color(colors.text_muted)
            .child(section.heading)
            .children((section.heading == "Hub settings").then(|| scope.name.clone()));
        let mut last = None;
        let pages = section.pages.iter().filter_map(|page| {
            let key = project(&page.id);
            if key.is_some() && key == last {
                return None;
            }
            last = key;
            let active = shown == Some(&page.id) || key.is_some() && key == shown.and_then(project);
            let item = row(&page.id, page.id.row_id(), page.icon, page.name.clone(), active, chosen, window);
            Some(item.children(key.map(|_| Icon::new(Lucide::ChevronRight).sized(look::IconSize::Regular, window))))
        });
        rows.line_over(cx).pt(look::Space::Small).child(heading).children(pages)
    });
    // Search gets the first Tab from the page. The familiar hub control remains above it.
    let strip = TOP_STRIP.height(window);
    let control = if scope.switcher.is_some() { look::ControlSize::Large.height(window) } else { px(0.0) };
    v_flex()
        .relative()
        .flex_none()
        .w(scope.width)
        .h_full()
        .pt(strip + control)
        .bg(colors.sidebar)
        .line_right(cx)
        .child(
            v_flex()
                .px(look::Space::Small)
                .pt(look::Space::Medium)
                .flex_1()
                .min_h_0()
                .child(search_field(search))
                .child(v_flex().id("settings-pages").flex_1().min_h_0().children(headed).overflow_y_scrollbar()),
        )
        .children(scope.switcher.map(|switcher| {
            div().absolute().top(strip).left(look::Space::Small).right(look::Space::Small).child(switcher)
        }))
}

pub(super) fn secondary(
    sections: &[Section],
    page: &Page,
    chosen: &Entity<Option<PageId>>,
    window: &Window,
    cx: &App,
) -> Option<Div> {
    let in_project = project(&page.id);
    let label = if in_project.is_some() {
        "Project settings"
    } else if app(&page.id) {
        "App settings"
    } else {
        return None;
    };
    let title = div()
        .px(look::Space::Large)
        .py(look::Space::Medium)
        .line_under(cx)
        .text_color(look::colors(cx).text_muted)
        .child(label);
    let name = in_project.map(|_| {
        div()
            .px(look::Space::Small)
            .py(look::Space::Medium)
            .typeset(look::Type::Heading, window)
            .truncate()
            .child(page.name.clone())
    });
    let pages = sections.iter().flat_map(|s| &s.pages).filter_map(|p| {
        if !app(&p.id) && project(&p.id).is_none() || project(&p.id) != in_project {
            return None;
        }
        let (label, icon, id) = match &p.id {
            PageId::ProjectGeneral(_) => ("General".into(), Lucide::Settings2, "project-general".into()),
            PageId::Repositories(_) => ("Repositories".into(), Lucide::GitBranch, "project-repositories".into()),
            PageId::ToolServers(_) => ("MCP servers".into(), Lucide::Plug, "settings-page-mcp".into()),
            PageId::Machines(_) => ("Machines".into(), Lucide::Cpu, "project-providers".into()),
            _ => (p.name.clone(), p.icon, p.id.row_id()),
        };
        Some(row(&p.id, id, icon, label, p.id == page.id, chosen, window))
    });
    Some(
        v_flex()
            .flex_none()
            .w(SECONDARY_WIDTH)
            .h_full()
            .pt(TOP_STRIP.height(window))
            .line_right(cx)
            .child(title)
            .child(v_flex().p(look::Space::Small).gap(look::Space::XSmall).children(name).children(pages)),
    )
}

fn search_field(search: &Entity<InputState>) -> impl IntoElement {
    look::field("settings-search", search, look::FieldKind::Boxed, look::ControlSize::Regular)
        .icon(IconName::Search)
        .after(look::key(look::KeyKind::Capped, FIND_KEY))
        .accessibility_label(SEARCH_SAYS)
}

fn row(
    target: &PageId,
    id: SharedString,
    icon: Lucide,
    label: SharedString,
    active: bool,
    chosen: &Entity<Option<PageId>>,
    window: &Window,
) -> look::ListRow {
    let (target, chosen) = (target.clone(), chosen.clone());
    look::list_row(id, look::RowSize::Regular)
        .listed(label.clone())
        .chosen(active)
        .on_click(move |_, _, cx| {
            chosen.update(cx, |chosen, cx| {
                *chosen = Some(target.clone());
                cx.notify();
            });
        })
        .child(Icon::new(icon).sized(look::IconSize::Large, window))
        .child(div().flex_1().min_w_0().truncate().child(label))
}
