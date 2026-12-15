use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{ButtonKind, IconSize, IconSizing as _, Lined as _, RowSize, Space, Typeset as _};

use super::{ProviderView, View, button, hint, muted, select, setting, status, title};

#[derive(Clone, Copy)]
enum Machine {
    Linux,
    Local,
    Farm,
    Release,
}

impl Machine {
    fn row(self, project: Option<ProviderView>, window: &Window, cx: &App) -> Div {
        let (icon, name, kind) = match self {
            Self::Linux => (Lucide::Server, "Linux sandbox", "Microsandbox"),
            Self::Local => (Lucide::HardDrive, "Local", "On Mac Studio"),
            Self::Farm => (Lucide::Cloud, "Build farm", "AWS  ·  us-west-2"),
            Self::Release => (Lucide::Cloud, "Release builds", "AWS  ·  us-east-1"),
        };
        let c = look::colors(cx);
        let identity = h_flex()
            .flex_1()
            .gap(Space::Medium)
            .child(Icon::new(icon).sized(IconSize::Large, window).text_color(c.text_muted))
            .child(v_flex().gap(Space::XSmall).child(div().emphasis().child(name)).child(hint(kind, window, cx)));
        let (middle, state) = if let Some(project) = project {
            let size = match self {
                Self::Linux if project == ProviderView::Resized => "6 CPUs  ·  10 GiB",
                Self::Linux => "4 CPUs  ·  8 GiB",
                Self::Local => "Host resources",
                Self::Farm => "8 CPUs  ·  32 GiB",
                Self::Release => "4 CPUs  ·  16 GiB",
            };
            let image = match self {
                Self::Linux if project != ProviderView::Other => status("Ready", true, window, cx),
                Self::Local => muted("No image", cx),
                Self::Farm if project == ProviderView::Other => status("Ready", true, window, cx),
                Self::Linux | Self::Farm | Self::Release => muted("Not built", cx),
            };
            (size, image)
        } else {
            let access = if matches!(self, Self::Release) { "roundhouse only" } else { "All projects" };
            (access, status("Connected", true, window, cx))
        };
        let cells = h_flex()
            .flex_1()
            .gap(Space::Medium)
            .child(identity)
            .child(div().w(px(192.0)).child(middle))
            .child(div().w(px(136.0)).child(state))
            .child(Icon::new(Lucide::ChevronRight).sized(IconSize::Regular, window).text_color(c.text_faint));
        let row = look::list_row(name, RowSize::Large).link(name).wraps().child(cells);
        div().py(look::ROWS_INSET).line_under(cx).child(row)
    }
}

fn providers(project: Option<ProviderView>, show_release: bool, window: &Window, cx: &App) -> Div {
    let (middle, end) = if project.is_some() { ("Workspace size", "Base image") } else { ("Available to", "Status") };
    let head = h_flex()
        .pb(Space::Medium)
        .px(Space::Medium)
        .line_under(cx)
        .child(hint("Provider", window, cx).flex_1())
        .child(hint(middle, window, cx).w(px(204.0)))
        .child(hint(end, window, cx).w(px(164.0)));
    v_flex()
        .child(head)
        .child(Machine::Linux.row(project, window, cx))
        .child(Machine::Local.row(project, window, cx))
        .child(Machine::Farm.row(project, window, cx))
        .children(show_release.then(|| Machine::Release.row(project, window, cx)))
}

pub(super) fn hub(page: ProviderView, window: &Window, cx: &App) -> Div {
    let header = h_flex()
        .child(title("Machine providers", window))
        .child(button("add", ButtonKind::Main, "Add provider").icon(Lucide::Plus));
    let choice = select("hub-default", "Linux sandbox", window);
    let default = setting("Hub default", "Projects use this provider unless they choose another.", choice, window, cx);
    v_flex().gap(Space::XXLarge).child(v_flex().gap(Space::Small).child(header).child(default)).child(providers(
        None,
        page != ProviderView::Hub,
        window,
        cx,
    ))
}

pub(super) fn project(view: View, window: &Window, cx: &App) -> Div {
    let name = view.project_name();
    let dedicated = view.page == ProviderView::Dedicated;
    let choice = if dedicated { "Release builds" } else { "Use hub default" };
    let note = if dedicated {
        "New workspaces start on Release builds."
    } else {
        "New workspaces start on Linux sandbox, the Mac Studio default."
    };
    let scope = if name == "roundhouse" {
        "Open a provider to set up workspaces for roundhouse."
    } else {
        "Open a provider to set up workspaces for timetable."
    };
    let header = v_flex().gap(Space::Small).child(title("Machines", window)).child(setting(
        "Default provider",
        note,
        select("default", choice, window),
        window,
        cx,
    ));
    let providers = v_flex().gap(Space::Large).child(muted(scope, cx)).child(providers(
        Some(view.page),
        name == "roundhouse",
        window,
        cx,
    ));
    v_flex()
        .gap(Space::XXLarge)
        .child(header)
        .child(providers)
        .child(h_flex().child(button("open-hub", ButtonKind::Quiet, "Manage machine providers").icon(Lucide::Server)))
}
