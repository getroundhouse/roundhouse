use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{
    BarKind, BarSize, ButtonKind, ControlSize, IconSize, IconSizing as _, Lined as _, RowSize, Space, TabWidth,
    Typeset as _,
};

use super::{ProviderView as P, back, button, heading, hint, input, muted, select, setting, status, title};

fn field(id: &'static str, value: &'static str, window: &mut Window, cx: &mut App) -> Div {
    div().w(px(224.0)).child(input(id, value, window, cx))
}

fn access(all: bool, window: &Window, cx: &App) -> Div {
    let (choice, note) = if all {
        ("All projects", "Includes projects added to Mac Studio later.")
    } else {
        ("roundhouse", "Only roundhouse can start workspaces here.")
    };
    setting("Available to", note, select("access", choice, window), window, cx)
}

pub(super) fn linux(page: P, window: &mut Window, cx: &mut App) -> Div {
    let sizes = page != P::Connection;
    let header = h_flex()
        .gap(Space::Large)
        .child(title("Linux sandbox", window))
        .child(status("Connected", true, window, cx))
        .child(button("test", ButtonKind::Outlined, "Test connection"));
    let tabs = look::bar(BarKind::Tabs, BarSize::Regular)
        .child(look::tab("connection", "General", TabWidth::Fits).showing(!sizes))
        .child(look::tab("sizes", "Machine sizes", TabWidth::Fits).showing(sizes));
    let body = if sizes {
        presets(page == P::Saved, window, cx)
    } else {
        v_flex()
            .child(setting("Name", "", field("name", "Linux sandbox", window, cx), window, cx))
            .child(setting(
                "Available to",
                "The hub default must be available to every project.",
                muted("All projects", cx),
                window,
                cx,
            ))
            .child(setting(
                "Remove provider",
                "Choose another hub default before removing Linux sandbox.",
                button("remove", ButtonKind::Removes, "Remove provider").off(true),
                window,
                cx,
            ))
    };
    v_flex()
        .gap(Space::XLarge)
        .child(h_flex().child(back("Machine providers")))
        .child(v_flex().gap(Space::Small).child(header).child(muted("Microsandbox  ·  Mac Studio", cx)))
        .child(tabs)
        .child(body)
}

fn presets(saved: bool, window: &Window, cx: &App) -> Div {
    let header = h_flex()
        .child(muted("Saved sizes are available to every project using Linux sandbox.", cx).flex_1())
        .child(button("add-size", ButtonKind::Outlined, "Add size").icon(Lucide::Plus));
    let mut table = v_flex().child(
        h_flex()
            .pb(Space::Small)
            .line_under(cx)
            .child(hint("Name", window, cx).flex_1())
            .child(hint("CPUs", window, cx).w(px(140.0)))
            .child(hint("Memory", window, cx).w(px(180.0))),
    );
    let sizes = [
        Some(("Small", "2", "4 GiB")),
        Some(("Standard", "4", "8 GiB")),
        saved.then_some(("Build", "6", "12 GiB")),
        Some(("Large", "8", "16 GiB")),
    ];
    for (name, cpus, ram) in sizes.into_iter().flatten() {
        table = table.child(
            h_flex()
                .py(Space::Medium)
                .line_under(cx)
                .child(div().flex_1().emphasis().child(name))
                .child(div().w(px(140.0)).child(cpus))
                .child(div().w(px(152.0)).child(ram))
                .child(
                    look::icon_button(name, ButtonKind::Quiet, ControlSize::Regular, Lucide::Ellipsis)
                        .tooltip("Size actions"),
                ),
        );
    }
    let default = setting(
        "Default size",
        "Projects can choose a different size for new workspaces.",
        select("default-size", "Standard", window),
        window,
        cx,
    );
    v_flex().gap(Space::XLarge).child(header).child(table).child(default)
}

pub(super) fn kind(window: &Window, cx: &App) -> Div {
    let header = v_flex()
        .gap(Space::Small)
        .child(title("Add provider", window))
        .child(muted("Choose how this hub will run workspaces.", cx));
    let mut choices = v_flex().line_over(cx);
    let colors = look::colors(cx);
    for (icon, name, description) in [
        (Lucide::HardDrive, "Local", "Run directly on this Mac with the tools installed here."),
        (Lucide::Server, "Microsandbox", "Start each workspace in a Linux virtual machine on this Mac."),
        (Lucide::Cloud, "AWS", "Connect an AWS account to start workspaces on EC2."),
    ] {
        let row = h_flex()
            .gap(Space::Medium)
            .flex_1()
            .child(Icon::new(icon).sized(IconSize::Large, window).text_color(colors.text_muted))
            .child(v_flex().flex_1().gap(Space::XSmall).child(div().emphasis().child(name)).child(hint(
                description,
                window,
                cx,
            )))
            .child(Icon::new(Lucide::ChevronRight).sized(IconSize::Regular, window).text_color(colors.text_faint));
        choices = choices.child(
            div()
                .py(look::ROWS_INSET)
                .line_under(cx)
                .child(look::list_row(name, RowSize::Large).link(name).wraps().child(row)),
        );
    }
    v_flex().gap(Space::XLarge).child(h_flex().child(back("Machine providers"))).child(header).child(choices)
}

fn connection(page: P, window: &mut Window, cx: &mut App) -> Div {
    let denied = page == P::Denied;
    let existing = matches!(page, P::Account | P::Remove);
    let mut test = h_flex().gap(Space::Large).child(button(
        "test",
        ButtonKind::Outlined,
        if denied { "Test again" } else { "Test connection" },
    ));
    if denied {
        test = test.child(status(
            "Allow the releases profile to list machine sizes in us-east-1, then try again.",
            false,
            window,
            cx,
        ));
    } else if existing || page == P::Tested {
        test = test.child(status("Connected", true, window, cx));
    }
    v_flex()
        .child(heading("AWS connection", window))
        .child(setting(
            "Profile",
            "The hub uses this AWS profile on Mac Studio to create machines.",
            field("profile", "releases", window, cx),
            window,
            cx,
        ))
        .child(setting("Region", "", select("region", "us-east-1", window), window, cx))
        .child(test.mt(Space::Large))
}

pub(super) fn account(page: P, window: &mut Window, cx: &mut App) -> Div {
    let existing = matches!(page, P::Account | P::Remove);
    let mut general = v_flex();
    let header = if existing {
        general = general.child(
            look::bar(BarKind::Tabs, BarSize::Regular)
                .child(look::tab("general", "General", TabWidth::Fits).showing(true))
                .child(look::tab("sizes", "Machine sizes", TabWidth::Fits)),
        );
        v_flex().gap(Space::Small).child(title("Release builds", window)).child(muted("AWS  ·  us-east-1", cx))
    } else {
        general = general.child(setting("Provider type", "", select("kind", "AWS", window), window, cx));
        v_flex().child(title("Add provider", window))
    };
    let footer = if existing {
        setting(
            "Remove provider",
            "Disconnect Release builds from Mac Studio.",
            button("remove", ButtonKind::Removes, "Remove provider"),
            window,
            cx,
        )
    } else {
        h_flex()
            .justify_end()
            .gap(Space::Small)
            .child(button("cancel", ButtonKind::Quiet, "Cancel"))
            .child(button("add", ButtonKind::Main, "Add provider").off(page == P::Denied))
    };
    v_flex()
        .gap(Space::XLarge)
        .child(h_flex().child(back("Machine providers")))
        .child(header)
        .child(
            general.child(setting("Name", "", field("name", "Release builds", window, cx), window, cx)).child(access(
                page == P::Availability,
                window,
                cx,
            )),
        )
        .child(connection(page, window, cx))
        .child(footer)
}

/// Installing a provider and making a connection are separate choices.
pub(super) fn software(page: P, window: &Window, cx: &App) -> Div {
    let browse = page == P::Browse;
    let title = if browse { "Browse providers" } else { "Provider settings" };
    let mut body =
        v_flex().gap(Space::XLarge).child(h_flex().child(back("Machine providers"))).child(super::title(title, window));
    if !browse {
        body = body
            .child(setting(
                "Default provider",
                "Available to every project.",
                select("default", "Linux sandbox", window),
                window,
                cx,
            ))
            .child(h_flex().child(heading("Installed providers", window).flex_1()).child(button(
                "browse",
                ButtonKind::Outlined,
                "Browse providers",
            )));
    }
    let mut list = v_flex().line_over(cx);
    let connect = |id| button(id, ButtonKind::Outlined, "Add connection");
    list = list.child(setting(
        "Microsandbox",
        "2 connections · Linux sandbox and Release builds",
        connect("sandbox"),
        window,
        cx,
    ));
    if browse {
        list = list.child(setting(
            "Amazon EC2",
            "Run workspaces on Amazon EC2 instances.",
            button("install", ButtonKind::Main, "Install"),
            window,
            cx,
        ));
    } else if page == P::Downloaded {
        list = list.child(setting("Amazon EC2", "No connections", connect("ec2"), window, cx));
    }
    body.child(list)
}
