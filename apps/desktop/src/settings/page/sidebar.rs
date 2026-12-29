use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::InputState;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, IconName, v_flex};
use gpui_kit::{
    AnyElement, App, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, SharedString,
    Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{IconSizing as _, InRegion as _, Lined as _, Typeset as _};

use super::navigation::Navigation;
use super::{FIND_KEY, Page, PageId, Section};
use crate::app::TOP_STRIP;

pub(super) const SECONDARY_WIDTH: Pixels = px(220.0);

pub(super) const SEARCH_SAYS: &str = "Search settings";
const APP_SETTINGS: &str = "App settings";
/// A heading's inset, which lines its name up with a page's icon.
const ROW_INSET: look::Space = look::Space::Small;

pub(super) struct Scope {
    pub width: Pixels,
    pub switcher: Option<AnyElement>,
    pub name: String,
}

fn app(id: &PageId) -> bool {
    matches!(
        id,
        PageId::General
            | PageId::Voice
            | PageId::Notifications
            | PageId::Permissions
            | PageId::ComputerAccess
            | PageId::Updates
    )
}

fn project(id: &PageId) -> Option<&protocol::model::ProjectId> {
    match id {
        PageId::ProjectGeneral(id)
        | PageId::Repositories(id)
        | PageId::Machines(id)
        | PageId::WorkspaceScripts(id)
        | PageId::ToolServers(id)
        | PageId::Credentials(id) => Some(id),
        _ => None,
    }
}

pub(super) fn grouped(id: &PageId) -> bool {
    app(id) || project(id).is_some()
}

fn app_entry(
    first: &Page,
    shown: Option<&PageId>,
    navigation: &Navigation,
    window: &Window,
    cx: &App,
) -> look::ListRow {
    let colors = look::colors(cx);
    row(&first.id, "settings-app".into(), Lucide::AppWindow, APP_SETTINGS.into(), navigation, window)
        .listed(APP_SETTINGS)
        .chosen(shown.is_some_and(app))
        .child(Icon::new(Lucide::ChevronRight).sized(look::IconSize::Regular, window).text_color(colors.text_faint))
}

fn section_heading(
    heading: &'static str,
    archived: Option<look::Button>,
    scope: &Scope,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let colors = look::colors(cx);
    div()
        .id(format!("settings-heading-{heading}"))
        .test_support()
        .group("projects-heading")
        .h(look::RowSize::Small.height(window))
        .px(ROW_INSET)
        .flex()
        .items_center()
        .justify_between()
        .typeset(look::Type::Detail, window)
        .text_color(colors.text_muted)
        .child(heading)
        .children(archived)
        .children((heading == "Hub settings").then(|| scope.name.clone()))
}

pub(super) fn sidebar(
    search: &Entity<InputState>,
    sections: &[Section],
    shown: Option<&PageId>,
    navigation: &Navigation,
    scope: Scope,
    window: &Window,
    cx: &App,
) -> impl IntoElement + use<> {
    let colors = look::colors(cx);
    let headed = sections.iter().map(|section| {
        let rows = v_flex().gap(look::Space::XSmall).mt(look::Space::Large);
        let archived = section
            .pages
            .iter()
            .any(|p| p.id == PageId::ArchivedProjects)
            .then(|| archive_link(navigation, shown, search, cx));
        let heading = section_heading(section.heading, archived, &scope, window, cx);
        if let Some(first) = section.pages.first().filter(|p| app(&p.id)) {
            return rows.child(heading).child(app_entry(first, shown, navigation, window, cx));
        }
        let mut last = None;
        let pages = section.pages.iter().filter_map(|page| {
            if page.id == PageId::ArchivedProjects {
                return None;
            }
            let key = project(&page.id);
            if key.is_some() && key == last {
                return None;
            }
            last = key;
            let active = shown == Some(&page.id) || key.is_some() && key == shown.and_then(project);
            let item = row(&page.id, page.id.row_id(), page.icon, page.name.clone(), navigation, window)
                .listed(page.name.clone())
                .chosen(active);
            Some(item.children(key.map(|_| Icon::new(Lucide::ChevronRight).sized(look::IconSize::Regular, window))))
        });
        rows.line_over(cx).pt(look::Space::Medium).child(heading).children(pages)
    });
    let empty = sections.is_empty() && navigation.layout.page.is_none();
    let pages = v_flex().id("settings-pages").flex_1().min_h_0().children(headed);
    // Lay the switcher above search but keep search first in the Tab order.
    crate::sidebar::navigation(window)
        .region(look::Region::LeftSidebar)
        .flex_col_reverse()
        .w(scope.width)
        .h_full()
        .gap(look::Space::Medium)
        .bg(colors.sidebar)
        .line_right(cx)
        .child(
            v_flex()
                .flex_1()
                .min_h_0()
                .child(search_field(search))
                .child(pages.children(empty.then(super::settings_view::nothing_found)).overflow_y_scrollbar()),
        )
        .children(scope.switcher)
}

pub(super) fn secondary(
    sections: &[Section],
    page: &Page,
    navigation: &Navigation,
    window: &Window,
    cx: &App,
) -> Option<Div> {
    let width = navigation.layout.secondary?;
    let in_project = project(&page.id);
    let label = if in_project.is_some() {
        "Project settings"
    } else if app(&page.id) {
        APP_SETTINGS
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
            PageId::WorkspaceScripts(_) => {
                ("Workspace scripts".into(), Lucide::SquareTerminal, "project-scripts".into())
            }
            PageId::Credentials(_) => ("Credentials".into(), Lucide::KeyRound, "project-credentials".into()),
            PageId::Machines(_) => ("Machines".into(), Lucide::Cpu, "project-providers".into()),
            _ => (p.name.clone(), p.icon, p.id.row_id()),
        };
        Some(row(&p.id, id, icon, label.clone(), navigation, window).listed(label).chosen(p.id == page.id))
    });
    Some(
        v_flex()
            .flex_none()
            .w(width)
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
    navigation: &Navigation,
    window: &Window,
) -> look::ListRow {
    let (target, navigation) = (target.clone(), navigation.clone());
    look::list_row(id, look::RowSize::Regular)
        .on_click(move |_, window, cx| navigation.choose(target.clone(), window, cx))
        .child(Icon::new(icon).sized(look::IconSize::Large, window))
        .child(div().flex_1().min_w_0().truncate().child(label))
}

fn archive_link(
    navigation: &Navigation,
    shown: Option<&PageId>,
    search: &Entity<InputState>,
    cx: &App,
) -> look::Button {
    let navigation = navigation.clone();
    let active = shown == Some(&PageId::ArchivedProjects);
    let button =
        look::button("settings-archived-projects", look::ButtonKind::Quiet, look::ControlSize::Small, "Archived")
            .icon(Lucide::Archive)
            .accessibility_label("Archived projects")
            .on(active)
            .on_click(move |_, window, cx| navigation.choose(PageId::ArchivedProjects, window, cx));
    if active || !search.read(cx).value().is_empty() { button } else { button.shown_while_over("projects-heading") }
}
