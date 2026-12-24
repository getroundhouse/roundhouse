use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, h_flex};
use gpui_kit::{
    AnyElement, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, TestSupportExt as _, Window,
};
use look::{Button, ButtonKind, ControlSize, Menu, MenuRow, Space};

const ARRANGE: &str = "Arrange workspaces";

pub fn sliders() -> Button {
    look::icon_button("sort-workspaces", ButtonKind::Quiet, ControlSize::Small, Lucide::Settings2)
        .tooltip(ARRANGE)
        .accessibility_label(ARRANGE)
}

pub fn clear_filter(name: &str) -> Button {
    look::button("clear-project-filter", ButtonKind::Quiet, ControlSize::Small, name.to_owned())
        .icon(IconName::Close)
        .tooltip("Show all projects")
        .accessibility_label(format!("Only {name}. Show all projects"))
        .gives_way()
        .on(true)
}

pub fn filter_projects() -> Button {
    look::icon_button("filter-projects", ButtonKind::Quiet, ControlSize::Small, Lucide::Funnel)
        .tooltip("Filter by project")
        .accessibility_label("Filter by project")
}

pub fn add_menu() -> Button {
    look::icon_button("sidebar-add", ButtonKind::Quiet, ControlSize::Small, Lucide::Plus)
        .tooltip("Add project or section")
        .accessibility_label("Add project or section")
}

pub fn project_action() -> MenuRow {
    look::menu_row("Add project").icon(Lucide::FolderPlus)
}

pub fn section_action() -> MenuRow {
    look::menu_row("Add section").icon(Lucide::ListPlus)
}

pub fn toolbar(
    arrange: impl IntoElement,
    picker: impl IntoElement,
    selected: Option<Button>,
    add: impl IntoElement,
    window: &Window,
) -> AnyElement {
    let controls = h_flex().flex_none().gap(Space::XSmall).child(arrange).child(picker);
    h_flex()
        .id("workspaces-heading")
        .w_full()
        .justify_between()
        .h(super::HEADING_SIZE.height(window))
        .child(h_flex().min_w_0().gap(Space::XSmall).child(controls).children(selected))
        .child(add)
        .test_support()
        .into_any_element()
}

pub fn group_and_sort(
    menu: Menu,
    layouts: impl IntoIterator<Item = MenuRow>,
    sorts: impl IntoIterator<Item = MenuRow>,
) -> Menu {
    let menu = layouts.into_iter().fold(menu.width(gpui_kit::px(187.0)).label("Group by"), Menu::row);
    let mut sorts = sorts.into_iter().peekable();
    if sorts.peek().is_none() {
        return menu;
    }
    sorts.fold(menu.separator().label("Sort by"), Menu::row)
}
