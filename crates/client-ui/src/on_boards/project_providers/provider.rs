use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div, px};
use look::on_boards::Undecided;
use look::{
    ButtonKind, CodeLines, ControlSize, IconSize, IconSizing as _, Lined as _, Space, TabWidth, Type, Typeset as _,
};

use super::builds::{self, Build};
use super::history;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProviderPage {
    First,
    Image(Build),
    History,
    ConfirmRollback,
    RolledBack,
    HistoryAction,
    Scripts,
    Local,
}

pub fn provider_page(page: ProviderPage) -> Undecided {
    Undecided::new(move |window, cx| {
        let colors = look::colors(cx);
        v_flex()
            .w(px(784.0))
            .bg(colors.pane)
            .text_color(colors.text)
            .typeset(Type::Body, window)
            .p(Space::XXLarge)
            .child(detail(page, window, cx))
            .into_any_element()
    })
}

pub(super) fn detail(page: ProviderPage, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let column = v_flex().gap(Space::XLarge);
    let label = |text: &'static str| div().text_color(colors.text_muted).child(text);
    let title = |name: &'static str| div().typeset(Type::PageTitle, window).child(name);
    let body = match page {
        ProviderPage::First => first(window, cx),
        ProviderPage::Image(build) => builds::image(build, window, cx),
        ProviderPage::History | ProviderPage::ConfirmRollback | ProviderPage::RolledBack => {
            history::page(page, window, cx)
        }
        ProviderPage::HistoryAction => builds::image(Build::Rebuilding, window, cx),
        ProviderPage::Scripts => scripts(cx),
        ProviderPage::Local => {
            return column
                .child(
                    v_flex()
                        .gap(Space::Small)
                        .child(title("Local"))
                        .child(label("Workspaces run directly on Mac Studio and share the tools installed there.")),
                )
                .child(div().typeset(Type::Heading, window).child("Workspace scripts"))
                .child(script_rows(cx));
        }
    };
    let about = v_flex().flex_1().gap(Space::Small).child(title("Linux sandbox")).child(
        h_flex().gap(Space::Small).child(div().emphasis().child("Microsandbox")).child(label("·  Ubuntu 24.04")),
    );
    let size = look::button("size", ButtonKind::Outlined, ControlSize::Regular, "16 CPUs  ·  10 GiB")
        .after(Icon::new(Lucide::ChevronDown).sized(IconSize::Small, window));
    let default_size = h_flex().gap(Space::Medium).child(label("Workspace default")).child(size);
    column.child(h_flex().child(about).child(default_size)).child(navigation(page)).child(body)
}

fn navigation(page: ProviderPage) -> look::Bar {
    let on_history = matches!(page, ProviderPage::History | ProviderPage::ConfirmRollback | ProviderPage::RolledBack);
    let history = look::tab("history", "Build history", TabWidth::Fits).showing(on_history);
    let tabs = look::bar(look::BarKind::Tabs, look::BarSize::Regular)
        .child(
            look::tab("image", "Base image", TabWidth::Fits)
                .showing(matches!(page, ProviderPage::First | ProviderPage::Image(_) | ProviderPage::HistoryAction)),
        )
        .children((page != ProviderPage::HistoryAction).then_some(history))
        .child(look::tab("scripts", "Workspace scripts", TabWidth::Fits).showing(page == ProviderPage::Scripts));
    if page == ProviderPage::HistoryAction {
        let open =
            look::button("history", ButtonKind::Quiet, ControlSize::Regular, "Build history").icon(Lucide::Activity);
        tabs.end(open)
    } else {
        tabs
    }
}

pub(super) fn offer(window: &Window, cx: &App) -> look::Card {
    let colors = look::colors(cx);
    let intro = v_flex()
        .gap(Space::Small)
        .child(div().typeset(Type::Heading, window).child("Start with your tools installed"))
        .child(
            div()
                .text_color(colors.text_muted)
                .child("Build both repositories once. Each new workspace gets the tools and build output."),
        );
    let actions = h_flex()
        .gap(Space::Small)
        .child(
            look::button("setup", ButtonKind::Main, ControlSize::Regular, "Set up with an agent")
                .icon(Lucide::PencilSparkles),
        )
        .child(look::button("manual", ButtonKind::Outlined, ControlSize::Regular, "Write a script"));
    look::card(look::CardKind::Inset, look::CardWidth::Fills).roomy().child(intro).child(actions)
}

fn first(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let included = h_flex()
        .gap(Space::Small)
        .child(Icon::new(Lucide::Folder).sized(IconSize::Regular, window).text_color(colors.text_muted))
        .child(div().emphasis().child("roundhouse"))
        .child(Icon::new(Lucide::Folder).sized(IconSize::Regular, window).text_color(colors.text_muted))
        .child(div().emphasis().child("signals"));
    v_flex().gap(Space::XLarge).child(offer(window, cx)).child(
        v_flex()
            .gap(Space::Small)
            .child(div().emphasis().child("The first workspace on Linux sandbox"))
            .child(
                div()
                    .text_color(colors.text_muted)
                    .child("The agent can try the build here with both repositories before proposing a script."),
            )
            .child(included),
    )
}

pub(super) fn lines(window: &Window, cx: &App) -> Div {
    v_flex().typeset_code(window, cx).line_height(CodeLines::File.height(window))
}

fn scripts(cx: &App) -> Div {
    v_flex()
        .child(
            div()
                .line_under(cx)
                .pb(Space::Large)
                .text_color(look::colors(cx).text_muted)
                .child("These scripts run in the workspace’s repository. Changing them leaves the base image alone."),
        )
        .child(script_rows(cx))
}

fn script_rows(cx: &App) -> Div {
    let row = |name: &'static str, when: &'static str, action: &'static str| {
        let text = v_flex()
            .flex_1()
            .gap(Space::XSmall)
            .child(div().emphasis().child(name))
            .child(div().text_color(look::colors(cx).text_muted).child(when));
        h_flex().line_under(cx).gap(Space::Large).py(Space::Large).child(text).child(look::button(
            name,
            ButtonKind::Outlined,
            ControlSize::Regular,
            action,
        ))
    };
    v_flex()
        .child(row("Setup script", "Runs after the workspace checks out its branch.", "Add setup script"))
        .child(row("Archive script", "Runs before the workspace is archived.", "Add archive script"))
}
