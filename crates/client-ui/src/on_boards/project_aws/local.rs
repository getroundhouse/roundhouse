use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div};
use look::{ButtonKind, IconSize, IconSizing as _, ListRow, RowSize, Space, TabWidth, Type, Typeset as _};

use super::parts::{self, button, muted};

/// The Local provider's details, with whose GitHub and AWS logins its workspaces use.
pub(super) fn details(window: &Window, cx: &App) -> Div {
    let header = h_flex()
        .gap(Space::Large)
        .child(parts::title("Local", window))
        .child(parts::working("Connected", window, cx))
        .child(button("test-provider", ButtonKind::Outlined, "Test connection"));
    let tabs = look::bar(look::BarKind::Tabs, look::BarSize::Regular)
        .child(look::tab("local-general", "General", TabWidth::Fits))
        .child(look::tab("local-credentials", "Credentials", TabWidth::Fits).showing(true))
        .child(look::tab("local-agents", "Agent installations", TabWidth::Fits));
    let github = v_flex().gap(Space::XSmall).child(choice(&GITHUB_MACHINE, window, cx)).child(choice(
        &GITHUB_PROJECT,
        window,
        cx,
    ));
    let aws =
        v_flex().gap(Space::XSmall).child(choice(&AWS_MACHINE, window, cx)).child(choice(&AWS_PROJECT, window, cx));
    v_flex()
        .gap(Space::XLarge)
        .child(v_flex().gap(Space::Small).child(header).child(muted("On this hub", cx)))
        .child(tabs)
        .child(muted("Changes apply when local workspaces start or restart.", cx).typeset(Type::Detail, window))
        .child(v_flex().gap(Space::Small).child(div().emphasis().child("GitHub")).child(github))
        .child(v_flex().gap(Space::Small).child(div().emphasis().child("AWS")).child(aws))
}

struct Choice {
    id: &'static str,
    icon: Lucide,
    name: &'static str,
    note: &'static str,
    login: &'static str,
    detail: &'static str,
    chosen: bool,
}

const GITHUB_MACHINE: Choice = Choice {
    id: "github-machine",
    icon: Lucide::Laptop,
    name: "This Mac",
    note: "Use this computer’s Git settings.",
    login: "ada",
    detail: "gh and SSH",
    chosen: false,
};

const GITHUB_PROJECT: Choice = Choice {
    id: "github-project",
    icon: Lucide::Folder,
    name: "Project accounts",
    note: "Git uses HTTPS. gh uses the same login.",
    login: "ada-roundhouse[bot]",
    detail: "Hub default",
    chosen: true,
};

const AWS_MACHINE: Choice = Choice {
    id: "aws-machine",
    icon: Lucide::Laptop,
    name: "This Mac",
    note: "Use this computer’s AWS login.",
    login: "",
    detail: "",
    chosen: true,
};

const AWS_PROJECT: Choice = Choice {
    id: "aws-project",
    icon: Lucide::Folder,
    name: "Project roles",
    note: "Projects without a role use this computer’s login.",
    login: "roundhouse-agents",
    detail: "roundhouse",
    chosen: false,
};

/// As the app draws whose GitHub login Local uses.
fn choice(choice: &Choice, window: &Window, cx: &App) -> ListRow {
    let colors = look::colors(cx);
    let two = |above: Div, below: &'static str| {
        v_flex().gap(Space::XSmall).child(above).child(muted(below, cx).typeset(Type::Detail, window))
    };
    let check = Icon::new(Lucide::Check).sized(IconSize::Regular, window).text_color(colors.text);
    let item = h_flex()
        .gap(Space::Medium)
        .flex_1()
        .min_w_0()
        .child(Icon::new(choice.icon).sized(IconSize::Large, window).text_color(colors.text_muted))
        .child(two(div().emphasis().child(choice.name), choice.note).flex_1().min_w_0())
        .child(two(div().child(choice.login), choice.detail).items_end())
        .child(check.opacity(if choice.chosen { 1.0 } else { 0.0 }));
    look::list_row(choice.id, RowSize::Large).wraps().chosen(choice.chosen).listed(choice.name).child(item)
}
