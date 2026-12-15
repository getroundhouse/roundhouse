use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, AppContext as _, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{
    BarSize, ButtonKind, ControlSize, IconSize, IconSizing as _, Lined as _, RowSize, Space, Type, Typeset as _,
};

use super::{SettingsPage, SettingsWindow, project};

pub(super) fn navigation(settings: &SettingsWindow, chrome: Div, window: &mut Window, cx: &mut App) -> Div {
    let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search settings"));
    let search = look::field("search", &input, look::FieldKind::Boxed, ControlSize::Regular)
        .icon(gpui_kit::component::IconName::Search)
        .after(look::key(look::KeyKind::Capped, "secondary-f"));
    let hub = group("Hub settings", settings.hub_name(), window, cx)
        .line_over(cx)
        .pt(Space::Small)
        .child(hub_pages(settings, window));
    // The open hub menu covers the first few rows without moving them.
    v_flex()
        .relative()
        .flex_none()
        .w(px(290.0))
        .h_full()
        .bg(look::colors(cx).sidebar)
        .line_right(cx)
        .pt(px(80.0))
        .child(
            v_flex()
                .pt(Space::Medium)
                .px(Space::Small)
                .child(search)
                .child(v_flex().mt(Space::Medium).child(app_entry(settings.page, window, cx)).child(hub))
                .child(projects(settings, window, cx)),
        )
        .child(chrome.absolute().top_0().left_0())
}

fn app_entry(page: SettingsPage, window: &Window, cx: &App) -> look::ListRow {
    row("App settings", Lucide::AppWindow, window)
        .chosen(page == SettingsPage::App)
        .child(div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child("This device"))
        .child(chevron(window, cx))
}

fn group(label: &'static str, scope: &'static str, window: &Window, cx: &App) -> Div {
    let heading = h_flex()
        .justify_between()
        .px(Space::Small)
        .h(RowSize::Small.height(window))
        .typeset(Type::Detail, window)
        .text_color(look::colors(cx).text_muted)
        .child(label)
        .child(scope);
    v_flex().mt(Space::Medium).gap(Space::XSmall).child(heading)
}

fn row(name: &'static str, icon: Lucide, window: &Window) -> look::ListRow {
    named_row(name, name, icon, window)
}

fn named_row(id: &'static str, name: &'static str, icon: Lucide, window: &Window) -> look::ListRow {
    look::list_row(id, RowSize::Regular)
        .listed(name)
        .child(Icon::new(icon).sized(IconSize::Large, window))
        .child(div().flex_1().child(name))
}

fn chevron(window: &Window, cx: &App) -> Icon {
    Icon::new(Lucide::ChevronRight).sized(IconSize::Regular, window).text_color(look::colors(cx).text_faint)
}

fn app_pages(window: &Window) -> Div {
    v_flex()
        .gap(Space::XSmall)
        .child(named_row("app-general", "General", Lucide::Settings2, window).chosen(true))
        .child(row("Voice", Lucide::Mic, window))
        .child(row("Notifications", Lucide::Bell, window))
        .child(row("Permissions", Lucide::Eye, window))
}

fn hub_pages(settings: &SettingsWindow, window: &Window) -> Div {
    let page = settings.page;
    let (providers, icon) = if settings.management.is_some() {
        ("Machine providers", Lucide::Server)
    } else {
        ("Available providers", Lucide::Cpu)
    };
    v_flex()
        .gap(Space::XSmall)
        .child(row("General", Lucide::Settings2, window))
        .child(row("Agents", Lucide::Bot, window))
        .child(row("Git", Lucide::GitBranch, window))
        .child(row(providers, icon, window).chosen(page == SettingsPage::HubProviders))
        .child(row("MCP servers", Lucide::Plug, window))
}

fn projects(settings: &SettingsWindow, window: &Window, cx: &App) -> Div {
    let names = if settings.studio {
        project::STUDIO_PROJECTS.iter().map(|&(name, _)| name).collect::<Vec<_>>()
    } else {
        vec!["roundhouse", "signal-box"]
    };
    group("Projects", "", window, cx).line_over(cx).pt(Space::Small).children(names.into_iter().map(|name| {
        row(name, Lucide::Folder, window)
            .chosen(settings.page.in_project() && name == project_name(settings))
            .child(chevron(window, cx))
    }))
}

fn project_name(settings: &SettingsWindow) -> &'static str {
    settings.management.map_or("roundhouse", |view| view.project_name())
}

pub(super) fn secondary(settings: &SettingsWindow, window: &Window, cx: &App) -> Option<Div> {
    let page = settings.page;
    let label = if settings.management.is_some() { "Machines" } else { "Machine providers" };
    let (label, current, pages) = if page.in_project() {
        let project =
            h_flex().justify_between().child(div().typeset(Type::Heading, window).child(project_name(settings))).child(
                look::icon_button("rename", ButtonKind::Quiet, ControlSize::Regular, Lucide::Pencil)
                    .tooltip("Rename project"),
            );
        let pages = v_flex()
            .gap(Space::XSmall)
            .child(row("Repositories", Lucide::GitBranch, window).chosen(page == SettingsPage::Repositories))
            .child(row(label, Lucide::Cpu, window).chosen(page != SettingsPage::Repositories));
        ("Project settings", Some(project), pages)
    } else if page == SettingsPage::App {
        ("App settings", None, app_pages(window))
    } else {
        return None;
    };
    let title = h_flex()
        .h(BarSize::Regular.height(window))
        .line_under(cx)
        .px(Space::Large)
        .text_color(look::colors(cx).text_muted)
        .child(label);
    let body = v_flex()
        .px(Space::Small)
        .children(current.map(|name| name.px(Space::Small).mt(Space::Large)))
        .child(pages.mt(Space::Small));
    let column = v_flex().flex_none().h_full().line_right(cx);
    let column = if settings.management.is_some() { column.w(px(220.0)).pt(px(40.0)) } else { column.w(px(238.0)) };
    Some(column.child(title).child(body))
}
