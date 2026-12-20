use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div};
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Lined as _, Space, Type, Typeset as _};

pub(super) fn repositories(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let row = |icon: Lucide, name: &'static str, source: &'static str, folder: &'static str| {
        h_flex()
            .gap(Space::Medium)
            .py(Space::Large)
            .line_under(cx)
            .child(Icon::new(icon).sized(IconSize::Large, window).text_color(colors.text_muted))
            .child(
                v_flex()
                    .flex_1()
                    .gap(Space::XSmall)
                    .child(div().emphasis().child(name))
                    .child(div().text_color(colors.text_muted).child(source)),
            )
            .child(div().typeset_code(window, cx).child(folder))
    };
    let manage = look::button("manage", ButtonKind::Outlined, ControlSize::Regular, "Manage repositories");
    let title = div().typeset(Type::PageTitle, window).child("Repositories");
    let intro = v_flex().gap(Space::Small).child(h_flex().justify_between().child(title).child(manage)).child(
        div()
            .text_color(colors.text_muted)
            .child("Choose one repository when you create a workspace. A base image includes both."),
    );
    v_flex().gap(Space::XLarge).child(intro).child(
        v_flex()
            .child(columns("Repository", "Folder in the image", window, cx))
            .child(row(Lucide::Folder, "roundhouse", "/src/roundhouse", "roundhouse/"))
            .child(row(Lucide::Github, "northwind/signals", "Managed by Roundhouse", "signals/")),
    )
}

pub(super) fn columns(first: &'static str, last: &'static str, window: &Window, cx: &App) -> Div {
    h_flex()
        .justify_between()
        .typeset(Type::Detail, window)
        .text_color(look::colors(cx).text_muted)
        .pb(Space::Small)
        .line_under(cx)
        .child(first)
        .child(last)
}

pub(super) const STUDIO_PROJECTS: &[(&str, &str)] = &[
    ("roundhouse", "getroundhouse/roundhouse and northwind/signals"),
    ("timetable", "northwind/timetable and northwind/routes"),
    ("dispatch", "northwind/dispatch"),
];

pub(super) fn studio_projects(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let title =
        v_flex().gap(Space::Small).child(div().typeset(Type::PageTitle, window).child("Projects on Mac Studio")).child(
            div()
                .text_color(colors.text_muted)
                .child("Choose a project to see its repositories and set up its machine providers."),
        );
    let project = |name: &'static str, repos: &'static str| {
        h_flex()
            .py(Space::Large)
            .gap(Space::Medium)
            .line_under(cx)
            .child(Icon::new(Lucide::Folder).sized(IconSize::Large, window).text_color(colors.text_muted))
            .child(
                v_flex()
                    .flex_1()
                    .gap(Space::XSmall)
                    .child(div().emphasis().child(name))
                    .child(div().text_color(colors.text_muted).child(repos)),
            )
            .child(Icon::new(Lucide::ChevronRight).sized(IconSize::Regular, window).text_color(colors.text_muted))
    };
    v_flex()
        .gap(Space::XLarge)
        .child(title)
        .child(v_flex().children(STUDIO_PROJECTS.iter().map(|&(name, repos)| project(name, repos))))
}

pub(super) fn app(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let setting = |name: &'static str, detail: &'static str, on| {
        h_flex()
            .py(Space::Large)
            .line_under(cx)
            .gap(Space::XLarge)
            .child(
                v_flex()
                    .flex_1()
                    .gap(Space::XSmall)
                    .child(div().emphasis().child(name))
                    .child(div().text_color(colors.text_muted).child(detail)),
            )
            .child(look::toggle(name, on).accessibility_label(name))
    };
    let title = v_flex().gap(Space::Small).child(div().typeset(Type::PageTitle, window).child("General")).child(
        div()
            .text_color(colors.text_muted)
            .child("These preferences apply to Roundhouse on this device, whichever hub you use."),
    );
    v_flex().gap(Space::XLarge).child(title).child(
        v_flex()
            .child(setting("Always expand thinking", "Show the agent’s thinking in full in the chat.", false))
            .child(setting(
                "Keep running in the menu bar",
                "Keep Roundhouse in the menu bar after you close the window.",
                true,
            )),
    )
}
