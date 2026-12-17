use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{ButtonKind, IconSize, IconSizing as _, Lined as _, RowSize, Space, Typeset as _};

use super::super::provider_list::configure_local;
use super::{ProviderView, View, button, hint, muted, select, setting, status, title};

#[derive(Clone, Copy)]
enum Machine {
    Linux,
    Local,
    Farm,
    Release,
}

impl Machine {
    fn row(self, project: ProviderView, window: &Window, cx: &App) -> Div {
        let (icon, name, kind) = match self {
            Self::Linux => (Lucide::Server, "Linux sandbox", "Microsandbox"),
            Self::Local => (Lucide::HardDrive, "Local", "Runs directly on Mac Studio"),
            Self::Farm => (Lucide::Cloud, "Build farm", "AWS  ·  us-west-2"),
            Self::Release => (Lucide::Cloud, "Release builds", "AWS  ·  us-east-1"),
        };
        let c = look::colors(cx);
        let identity = h_flex()
            .flex_1()
            .gap(Space::Medium)
            .child(Icon::new(icon).sized(IconSize::Large, window).text_color(c.text_muted))
            .child(v_flex().gap(Space::XSmall).child(div().emphasis().child(name)).child(hint(kind, window, cx)));
        let (size, ready) = match self {
            Self::Local => {
                return h_flex()
                    .px(Space::Medium)
                    .py(Space::Medium)
                    .mb(Space::Large)
                    .child(identity)
                    .child(configure_local());
            }
            Self::Linux if project == ProviderView::Resized => ("6 CPUs  ·  10 GiB", true),
            Self::Linux => ("4 CPUs  ·  8 GiB", project != ProviderView::Other),
            Self::Farm => ("8 CPUs  ·  32 GiB", project == ProviderView::Other),
            Self::Release => ("4 CPUs  ·  16 GiB", false),
        };
        let image = if ready { status("Ready", true, window, cx) } else { muted("Not built", cx) };
        let cells = h_flex()
            .flex_1()
            .gap(Space::Medium)
            .child(identity)
            .child(div().w(px(192.0)).child(size))
            .child(div().w(px(136.0)).child(image))
            .child(Icon::new(Lucide::ChevronRight).sized(IconSize::Regular, window).text_color(c.text_faint));
        let row = look::list_row(name, RowSize::Large).link(name).wraps().child(cells);
        div().py(look::ROWS_INSET).line_under(cx).child(row)
    }
}

fn providers(project: ProviderView, show_release: bool, window: &Window, cx: &App) -> Div {
    let head = h_flex()
        .pb(Space::Medium)
        .px(Space::Medium)
        .line_under(cx)
        .child(hint("Provider", window, cx).flex_1())
        .child(hint("Workspace size", window, cx).w(px(204.0)))
        .child(hint("Base image", window, cx).w(px(164.0)));
    v_flex()
        .child(Machine::Local.row(project, window, cx))
        .child(head)
        .child(Machine::Farm.row(project, window, cx))
        .child(Machine::Linux.row(project, window, cx))
        .children(show_release.then(|| Machine::Release.row(project, window, cx)))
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
    let title = h_flex()
        .child(title("Machines", window))
        .child(button("open-hub", ButtonKind::Quiet, "Manage providers on hub").icon(Lucide::Server));
    let header = v_flex().gap(Space::Small).child(title).child(setting(
        "Default provider",
        note,
        select("default", choice, window),
        window,
        cx,
    ));
    v_flex().gap(Space::Medium).child(header).child(providers(view.page, name == "roundhouse", window, cx))
}
